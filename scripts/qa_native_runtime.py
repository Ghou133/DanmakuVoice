"""Static checks for the ordinary Windows x64 MSVC preview and sign-in DLL.

Use the corresponding release/build/danmakuvoice-native-*/out for --sfnt-dir.
Compare its three build outputs with loaded EXE bytes. Run the separate Rust
DirectWrite parity test to check decoding itself. No application or DLL is run.
Exit 0 = checked, 1 = mismatch, 2 = malformed, unsupported or missing inputs.
"""

import argparse
import hashlib
import json
from pathlib import Path
import re
import stat
import struct
import sys

from qa_native_assets import MAX_PE, inspect, pe_layout, read_source
from qa_native_source_zip import EMBEDDED, EMBEDDED_SHA, json_members

EXE = "DanmakuVoice-native-preview.exe"
AUTH = "danmakuvoice_doubao_auth_window.dll"
ABI = "dv_doubao_window_v1"
TARGET = "x86_64-pc-windows-msvc"
FONTS = "crates/desktop/ui/fonts/"
STEMS = ("DanmakuVoiceSerifSC-Medium", "InstrumentSerif-Regular", "InstrumentSerif-Italic")
MARKERS = (
    b"DV_QA_BACKUP_RESIDENT_ROOT_V1",
    b"--qa-resident", b"--qa-controller-receive", b"--qa-controller-login", b"--qa-core-flow",
    b"--synthetic-feed", b"--voice-editor-fixture", b"--overlay-preview-fixture",
    b"--scene-time-ms", b"--fixture-seconds", b"danmakuvoice-native-login-trial-",
    b"--native-login-trial is a separate temporary sign-in mode",
    b"--native-receive-trial is a separate private room receive mode",
)
# Keep the main EXE free of dynamic CRT dependencies. The separately loaded
# MSVC WebView2 component can use the same inbox UCRT API sets documented in
# package-portable.ps1. Never exempt VCRUNTIME, MSVCP, or a sibling loader.
AUTH_UCRT = {f"api-ms-win-crt-{part}-l1-1-0.dll" for part in (
    "math", "string", "convert", "heap", "utility", "time", "runtime", "stdio", "locale",
)}
CRT = re.compile(r"(?:vcruntime|msvcp|msvcr|concrt|vcomp|vccorlib|ucrtbase|api-ms-win-crt-)")
FORBIDDEN = re.compile(
    r"webview|msedge|edgehtml|tauri|(^|[-_.])(?:lib)?wry([-_.0-9]|$)|"
    r"^(?:lib)?(?:ffmpeg|avcodec|avdevice|avfilter|avformat|avutil|swresample|swscale|postproc)([-_.0-9]|$)|"
    r"^(?:libgcc|libstdc\+\+|libwinpthread)|^danmakuvoice_doubao_auth_window\.dll$"
)


class Mismatch(ValueError):
    pass


def read_file(path, limit):
    info = path.lstat()
    if (not stat.S_ISREG(info.st_mode) or getattr(info, "st_file_attributes", 0) & 0x400
            or not 0 < info.st_size <= limit):
        raise ValueError(f"expected bounded regular file: {path.name}")
    with path.open("rb") as stream:
        data = stream.read(info.st_size + 1)
    if len(data) != info.st_size:
        raise ValueError(f"file changed during read: {path.name}")
    return data


def windows_assets(root, commit, sfnt_dir):
    # The OBS browser source still embeds the original WOFF2 files. Check
    # those as well as the desktop's DirectWrite-generated read-only data.
    assets = read_source(root, commit, extra=(FONTS + "DanmakuVoiceSerifSC-Black.woff2", EMBEDDED))
    if hashlib.sha256(assets[EMBEDDED]).hexdigest() != EMBEDDED_SHA:
        raise Mismatch("Git FFmpeg differs from the pinned decoder")
    if len({assets[FONTS + f"DanmakuVoiceSerifSC-{weight}.woff2"]
            for weight in ("Medium", "Bold", "Black")}) != 1:
        raise Mismatch("CJK source fonts no longer share one variable face")
    decoded = {}
    for stem in STEMS:
        source = assets[FONTS + stem + ".woff2"]
        name = stem + ".sfnt"
        data = read_file(sfnt_dir / name, 64 * 1024 * 1024)
        # The WOFF2 file length sits between flavor and numTables.
        if (len(source) < 48 or source[:4] != b"wOF2"
                or int.from_bytes(source[8:12], "big") != len(source)
                or len(data) < 12 or data[:4] not in (b"OTTO", b"\0\1\0\0")
                or data[:6] != source[4:8] + source[12:14]
                or len(data) != int.from_bytes(source[16:20], "big")):
            raise Mismatch(f"invalid SFNT header for {name}")
        decoded[f"OUT_DIR/{name}"] = data
    if len(set(decoded.values())) != len(STEMS):
        raise Mismatch("expected three distinct decoded display faces")
    return assets | decoded


class PeImage:
    """Read named direct/delayed imports and the exported sign-in ABI on disk."""

    def __init__(self, image, dll):
        self.data = image
        _, opt, size, self.sections = pe_layout(image, dll=dll)
        self.count = struct.unpack_from("<I", image, opt + 108)[0]
        self.directories = opt + 112
        if self.count > (size - 112) // 8:
            raise ValueError("PE directory count exceeds optional header")
        if not struct.unpack_from("<H", image, opt - 2)[0] & 2:
            raise ValueError("PE image lacks executable characteristic")

    def directory(self, index):
        if index >= self.count:
            return 0, 0
        return struct.unpack_from("<II", self.data, self.directories + index * 8)

    def span(self, rva, length, *, executable=False):
        for first, end, offset, flags in self.sections:
            if first <= rva and rva + length <= end and (not executable or flags & 0x20000000):
                return offset + rva - first, end - rva
        raise ValueError("PE address outside a matching file-backed section")

    def name(self, rva):
        pos, available = self.span(rva, 1)
        end = self.data.find(b"\0", pos, pos + min(available, 256))
        if end <= pos:
            raise ValueError("empty or unterminated PE name")
        return self.data[pos:end].decode("ascii")

    def imports(self, *, delayed=False):
        rva, size = self.directory(13 if delayed else 1)
        if not (rva or size):
            return []
        desc = struct.Struct("<8I" if delayed else "<5I")
        if not desc.size <= size <= desc.size * 4096:
            raise ValueError("unsupported PE import directory size")
        start, _ = self.span(rva, size)
        names = set()
        for pos in range(start, start + size - desc.size + 1, desc.size):
            fields = desc.unpack_from(self.data, pos)
            if not any(fields):
                return sorted(names)
            if delayed and fields[0] != 1:
                raise ValueError("expected RVA-based x64 delayed imports")
            name = self.name(fields[1 if delayed else 3]).lower()
            if not re.fullmatch(r"[a-z0-9_.+-]+\.(?:dll|drv)", name):
                raise ValueError("unexpected PE import name")
            names.add(name)
        raise ValueError("unterminated PE import directory")

    def require_auth_export(self):
        rva, size = self.directory(0)
        if size < 40:
            raise Mismatch("sign-in DLL has no exports")
        start, _ = self.span(rva, size)
        count, named, addresses, names, ordinals = struct.unpack_from("<5I", self.data, start + 20)
        if not (1 <= count <= 65536 and 1 <= named <= 65536):
            raise ValueError("unsupported PE export table size")
        funcs, _ = self.span(addresses, 4 * count)
        labels, _ = self.span(names, 4 * named)
        indexes, _ = self.span(ordinals, 2 * named)
        found = 0
        for i in range(named):
            if self.name(struct.unpack_from("<I", self.data, labels + 4 * i)[0]) != ABI:
                continue
            ordinal = struct.unpack_from("<H", self.data, indexes + 2 * i)[0]
            if ordinal >= count:
                raise ValueError("invalid sign-in ABI ordinal")
            address = struct.unpack_from("<I", self.data, funcs + 4 * ordinal)[0]
            if rva <= address < rva + size:
                raise Mismatch("forwarded sign-in ABI")
            self.span(address, 1, executable=True)
            found += 1
        if found != 1:
            raise Mismatch(f"expected one executable {ABI} export")


def check_binary(directory, filename, record, pin):
    dll = filename == AUTH
    data = read_file(directory / filename, MAX_PE)
    digest = hashlib.sha256(data).hexdigest()
    if record.get("sha256") != digest or record.get("bytes") != len(data):
        raise Mismatch(f"{filename} size or SHA-256 differs from preview.json")
    if pin is not None and digest != pin.lower():
        raise Mismatch(f"{filename} differs from external SHA-256")
    marker = next((token for token in MARKERS if token in data), None)
    if marker:
        raise Mismatch(f"{filename} contains QA/trial marker {marker.decode()}")
    pe = PeImage(data, dll)
    direct, delayed = pe.imports(), pe.imports(delayed=True)
    if not direct:
        raise Mismatch(f"{filename} has no direct imports")
    dependencies = set(direct + delayed)
    blocked = {name for name in dependencies if FORBIDDEN.search(name) or CRT.match(name)}
    if dll:
        pe.require_auth_export()
        blocked -= AUTH_UCRT
    if blocked:
        raise Mismatch(f"{filename} has unexpected imports: {', '.join(sorted(blocked))}")
    return data, {
        "file": filename, "sha256": digest, "bytes": len(data),
        "external_pin_verified": pin is not None, "image": "x64 DLL" if dll else "x64 GUI EXE",
        "direct_imports": direct, "delay_imports": delayed,
        "windows_ucrt_api_sets": sorted(dependencies & AUTH_UCRT),
        "verified_exports": [ABI] if dll else [],
    }


def check(args):
    raw = read_file(args.package_dir / "preview.json", 64 * 1024)
    manifest = json_members(raw)
    if not isinstance(manifest, dict) or len(set(key.casefold() for key in manifest)) != len(manifest):
        raise ValueError("invalid or ambiguous preview manifest")
    if (manifest.get("sourceCommit") != args.commit or manifest.get("target") != TARGET
            or manifest.get("profile") != "release" or manifest.get("qaFixtures") is not False
            or manifest.get("importAuditRequired") is not True
            or manifest.get("crtModeRequested") != "Rust +crt-static"
            or manifest.get("portableRun") != EXE or manifest.get("offlineRun") != EXE + " --offline-engine"
            or any(key.casefold().startswith(("qa", "nativelogintrial", "nativereceivetrial"))
                   for key in manifest if key != "qaFixtures")):
        raise Mismatch("expected ordinary MSVC static-CRT preview metadata for this commit")
    auth = manifest.get("officialSignInWindow")
    if not isinstance(auth, dict) or auth.get("file") != AUTH:
        raise Mismatch("missing or incorrect sign-in DLL record")
    image, app_info = check_binary(args.package_dir, EXE, manifest, args.exe_sha256)
    _, auth_info = check_binary(args.package_dir, AUTH, auth, args.dll_sha256)
    assets = inspect(image, windows_assets(args.repo, args.commit, args.sfnt_dir))
    missing = [name for row in assets["assets"] if row["rdata_file_offset"] is None
               for name in row["source_paths"]]
    if missing:
        raise Mismatch("assets absent from read-only EXE data: " + ", ".join(missing))
    return {
        "result": "verified", "scope": "ordinary-msvc-preview-static-inputs",
        "source_commit": args.commit, "target": TARGET, "crt_requested": manifest["crtModeRequested"],
        "manifest_sha256": hashlib.sha256(raw).hexdigest(), "exe": app_info, "auth_dll": auth_info,
        "assets": assets["assets"], "qa_trial_markers_absent": True,
        "not_verified": ["compiler provenance or bit reproduction", "DirectWrite decoding parity",
                         "dynamic loading, launch or sign-in", "license clearance or release readiness"],
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--package-dir", type=Path, required=True, help="plain write-native-preview.ps1 output")
    parser.add_argument("--sfnt-dir", type=Path, required=True, help="matching native-shell build script OUT_DIR")
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--commit", required=True, help="trusted full lowercase local commit ID")
    parser.add_argument("--exe-sha256", help="optional independent EXE digest")
    parser.add_argument("--dll-sha256", help="optional independent sign-in DLL digest")
    args = parser.parse_args(argv)
    try:
        report, code = check(args), 0
    except Mismatch as error:
        report, code = {"result": "mismatch", "reason": str(error)}, 1
    except (OSError, ValueError, struct.error) as error:
        reason = str(error) if type(error) is ValueError else type(error).__name__
        report, code = {"result": "inconclusive", "reason": reason}, 2
    print(json.dumps(report, sort_keys=True))
    return code


if __name__ == "__main__":
    sys.exit(main())
