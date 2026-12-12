"""Compare the native candidate's embedded project fonts and tray icon with Git.

Read-only, no EXE/GUI launch or package extraction. Use a trusted, explicit full
local Git commit. This checks presence of exact asset bytes, not build provenance,
visual rendering/selected font weight, or delivery of corresponding license texts.
Exit 0 = all checked contents match; 1 = missing content; 2 = inconclusive.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys

ASSETS = (
    "crates/desktop/ui/fonts/DanmakuVoiceSerifSC-Medium.woff2",
    "crates/desktop/ui/fonts/DanmakuVoiceSerifSC-Bold.woff2",
    "crates/desktop/ui/fonts/InstrumentSerif-Regular.woff2",
    "crates/desktop/ui/fonts/InstrumentSerif-Italic.woff2",
    "crates/desktop/icons/tray.rgba",
)
MAX_PE = 256 * 1024 * 1024
MAX_ASSET = 16 * 1024 * 1024


def pe_layout(image, *, dll=False):
    """Return checked PE32+ section extents for file-backed RVA lookups."""
    if len(image) < 64 or image[:2] != b"MZ":
        raise ValueError("missing DOS header")
    pe = struct.unpack_from("<I", image, 0x3c)[0]
    if not 64 <= pe <= len(image) - 24 or image[pe:pe + 4] != b"PE\0\0":
        raise ValueError("invalid PE header")
    machine, count = struct.unpack_from("<HH", image, pe + 4)
    opt_size = struct.unpack_from("<H", image, pe + 20)[0]
    opt = pe + 24
    table = opt + opt_size
    if machine != 0x8664 or not 1 <= count <= 96 or opt_size < 112 or table + count * 40 > len(image):
        raise ValueError("expected a bounded Windows x64 PE section table")
    if bool(struct.unpack_from("<H", image, pe + 22)[0] & 0x2000) != dll:
        raise ValueError("unexpected Windows EXE/DLL image type")
    if struct.unpack_from("<H", image, opt)[0] != 0x20b or (
            not dll and struct.unpack_from("<H", image, opt + 68)[0] != 2):
        raise ValueError("expected a PE32+ Windows GUI image")
    headers = struct.unpack_from("<I", image, opt + 60)[0]
    if not table + count * 40 <= headers <= len(image):
        raise ValueError("invalid PE header extent")
    mapped_size = struct.unpack_from("<I", image, opt + 56)[0]
    if mapped_size < headers:
        raise ValueError("invalid mapped image extent")
    ranges, sections = [], []
    mapped = []
    result = None
    for pos in range(table, table + count * 40, 40):
        name = image[pos:pos + 8]
        virtual, rva, raw, start = struct.unpack_from("<4I", image, pos + 8)
        flags = struct.unpack_from("<I", image, pos + 36)[0]
        # MSVC uses VirtualSize for initialized sections; an unexpected
        # overlapping virtual section cannot attest to distinct loaded bytes.
        if virtual:
            if rva < headers or rva + virtual > mapped_size:
                raise ValueError("virtual section outside mapped image")
            if any(rva < hi and rva + virtual > lo for lo, hi in mapped):
                raise ValueError("overlapping virtual sections")
            mapped.append((rva, rva + virtual))
        if raw:
            end = start + raw
            if not headers <= start < end <= len(image):
                raise ValueError("section outside image")
            for lo, hi in ranges:
                if start < hi and end > lo:
                    raise ValueError("overlapping raw sections")
            ranges.append((start, end))
        if min(virtual, raw):
            sections.append((rva, rva + min(virtual, raw), start, flags))
        if name == b".rdata\0\0":
            # initialized data, read; no write, execute, or discardable bit.
            if result is not None or (flags & 0xe2000040) != 0x40000040 or not min(virtual, raw):
                raise ValueError("missing or ambiguous read-only initialized data")
            result = (start, start + min(virtual, raw))
    if result is None:
        raise ValueError("no .rdata section (unsupported linker layout)")
    return result, opt, opt_size, sections


def rdata(image):
    """Limit matches to contiguous loaded content in MSVC's read-only .rdata."""
    return pe_layout(image)[0]


def git(root, *args):
    result = subprocess.run(
        ["git", "--no-replace-objects", "-c", "protocol.allow=never", "-C", str(root), "cat-file", *args],
        capture_output=True, check=False,
        env=dict(os.environ, GIT_NO_LAZY_FETCH="1", GIT_TERMINAL_PROMPT="0"),
    )
    if result.returncode:
        raise ValueError("Git cannot resolve the requested local commit or a required asset")
    return result.stdout


def read_source(root, commit, *, extra=()):
    if not re.fullmatch("[0-9a-f]{40}", commit) or git(root, "-t", commit).strip() != b"commit":
        raise ValueError("expected a full local Git commit ID")
    contents = {}
    for path in (*ASSETS, *extra):
        spec = f"{commit}:{path}"
        length = int(git(root, "-s", spec))
        if not 0 < length <= MAX_ASSET:
            raise ValueError(f"unexpected asset size: {path}")
        blob = git(root, "blob", spec)
        if len(blob) != length:
            raise ValueError(f"incomplete Git blob: {path}")
        if path.endswith(".woff2") and not blob.startswith(b"wOF2"):
            raise ValueError(f"invalid WOFF2 source: {path}")
        if path.endswith(".rgba") and len(blob) != 32 * 32 * 4:
            raise ValueError(f"invalid tray dimensions: {path}")
        contents[path] = blob
    return contents


def inspect(image, assets):
    lo, hi = rdata(image)
    # The CJK weight aliases can be byte-identical variable fonts, and the
    # linker can coalesce their constants. Report identities, not copy count.
    groups = {}
    for name, blob in assets.items():
        if not blob:
            raise ValueError("empty asset")
        groups.setdefault(blob, []).append(name)
    rows = []
    for blob, names in groups.items():
        at = image.find(blob, lo, hi)
        rows.append({"source_paths": names, "sha256": hashlib.sha256(blob).hexdigest(),
                     "bytes": len(blob), "rdata_file_offset": None if at < 0 else at})
    return {"scope": "embedded-project-asset-content-only", "exe_sha256": hashlib.sha256(image).hexdigest(),
            "assets": rows, "match": all(row["rdata_file_offset"] is not None for row in rows)}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--commit", required=True, help="expected full 40-character local Git commit")
    args = parser.parse_args(argv)
    try:
        if not args.exe.is_file() or not 0 < args.exe.stat().st_size <= MAX_PE:
            raise ValueError("not a bounded ordinary candidate executable")
        with args.exe.open("rb") as f:
            image = f.read(MAX_PE + 1)
        if len(image) > MAX_PE:
            raise ValueError("candidate grew outside size bound")
        report = inspect(image, read_source(args.repo, args.commit))
    except (ValueError, OSError) as exc:
        print(f"Inconclusive: {exc}", file=sys.stderr)
        return 2
    report["source_commit"] = args.commit
    print(json.dumps(report, indent=2))
    return 0 if report["match"] else 1


if __name__ == "__main__":
    sys.exit(main())
