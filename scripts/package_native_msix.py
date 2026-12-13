"""Prepare and independently verify the unsigned x64 native Store payload.

Only the release build director calls this module. No installation, signing or
publication. All comparisons use the clean source archive, never a portable
profile, historic audit ZIP, or an executable discovered on the system.
"""
import argparse
import hashlib
import io
import json
import re
import struct
import tarfile
import tomllib
from pathlib import Path
from types import SimpleNamespace
from urllib.parse import unquote
from zipfile import ZipFile

import package_msix as msix
import qa_native_licenses as licenses
import qa_native_msix as check_msix
import qa_native_runtime as runtime
import qa_native_source_zip as sources

PRODUCT = "9P4DFD8HGN03"
FAMILY = "CurePirsm.334999D231AD4_srm51y1gxbpqm"
PREVIOUS = "1.3.8.0"
EXE = "DanmakuVoice.exe"
BINS = frozenset((EXE, runtime.AUTH, "ffmpeg.exe"))
DEP_REPORTS = ("danmakuvoice-native", "danmakuvoice-doubao-auth-window")
SOURCE = "DanmakuVoice-source.zip"
SUBMISSION = "DanmakuVoice-store-submission.msix"


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def encoded(value):
    return (json.dumps(value, indent=2, ensure_ascii=False, sort_keys=True) + "\n").encode()


def verified(data, expected, label):
    if not data or msix.digest(data) != expected:
        raise ValueError(f"Missing or mismatched material: {label}")
    return data


def app_files(read, package, audit, commit):
    if (audit.get("result") != "verified" or audit.get("source_commit") != commit
            or audit.get("target") != runtime.TARGET or audit.get("qa_trial_markers_absent") is not True):
        raise ValueError("Unexpected runtime audit")
    files = {}
    for kind, name, installed in (("exe", runtime.EXE, EXE), ("auth_dll", runtime.AUTH, runtime.AUTH)):
        record = audit[kind]
        if record["file"] != name:
            raise ValueError("Unexpected native filename")
        files[installed] = verified((package / name).read_bytes(), record["sha256"], name)
    files["ffmpeg.exe"] = verified(read(sources.EMBEDDED), msix.FFMPEG_SHA256, "FFmpeg")
    return files


def notices(read, files, report_pair, sdk):
    """Copy original notices from exact .crate members, no tar extraction."""
    records = {}
    sdk_count = 0
    for target, report in zip(DEP_REPORTS, report_pair, strict=True):
        if (report["package"] != target or report["target"] != runtime.TARGET
                or report["features"] or report["default_features"] is not True
                or report["result"] != "inventory-complete" or report["blockers"]
                or not report["packages"] or report["cargo_lock_sha256"] != msix.digest(read("Cargo.lock"))):
            raise ValueError("License inventory does not match the release")
        for path, value in report["project_materials"].items():
            verified(read(path), value, path)
        for row in report["packages"]:
            if "workspace_source" in row:
                continue
            label = row["name"] + "-" + row["version"]
            if label in records and records[label] != row:
                raise ValueError("Conflicting crate inventories")
            records[label] = row
    for label, row in sorted(records.items()):
        filename = "third-party/Rust/crate-archives/" + label + ".crate"
        raw = verified(read(filename), row["archive_sha256"], filename)
        wanted = row["notices"]
        if not wanted and not row.get("supplements"):
            raise ValueError("Missing attribution for " + label)
        if wanted:
            with tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz") as crate:
                for name, checksum in wanted.items():
                    check_msix.member_key(name)
                    entry = crate.getmember(label + "/" + name)
                    if not entry.isfile() or not 0 < entry.size <= 8 * 1024 * 1024:
                        raise ValueError("Invalid notice " + name)
                    key = "third-party/Rust/" + label + "/" + name
                    files[key] = verified(crate.extractfile(entry).read(), checksum, key)
        # Embedded copyright headers are preserved with their corresponding
        # upstream license supplements and member digests in the inventory.
        for name, checksum in row.get("supplements", {}).items():
            key = "third-party/license-supplements/" + name
            files[key] = verified(read(key), checksum, key)
        if "microsoft_sdk" in row:
            sdk_count += 1
            if (row["microsoft_sdk"]["sdk_sha256"] != licenses.WEBVIEW2_SDK_SHA256
                    or sha(sdk) != licenses.WEBVIEW2_SDK_SHA256):
                raise ValueError("Unverified SDK notice source")
            with ZipFile(sdk) as archive:
                files["third-party/WebView2/LICENSE.txt"] = verified(
                    archive.read("LICENSE.txt"), licenses.WEBVIEW2_LICENSE_SHA256, "WebView2 license")
                files["third-party/WebView2/NOTICE.txt"] = archive.read("NOTICE.txt")
    if not records or sdk_count != 1:
        raise ValueError("Incomplete native dependency inventories")
    files["third-party/Rust/inventory.json"] = encoded(records)
    files["third-party/Rust/Cargo.lock"] = read("Cargo.lock")
    files["third-party/license-supplements/manifest.json"] = read(sources.SUPPLEMENT_INDEX)
    for name in ("OFL.txt", "OFL-InstrumentSerif.txt"):
        files["third-party/Fonts/" + name] = read(runtime.FONTS + name)
    for name in ("COPYING.LGPLv2.1", "LICENSE.md"):
        key = "third-party/FFmpeg/" + name
        files[key] = verified(read(key), sources.DECODER_MATERIALS[key], key)
    return len(records)


def payload(args):
    report = sources.check(args.source, msix.ROOT, args.commit)
    if report["result"] != "exact-source-inputs-verified":
        raise ValueError("Expected complete, clean matching sources")
    audit = runtime.check(SimpleNamespace(
        repo=msix.ROOT, commit=args.commit, sfnt_dir=args.fonts, package_dir=args.package,
        exe_sha256=None, dll_sha256=None))
    with ZipFile(args.source) as archive:
        def read(name):
            return archive.read(f"DanmakuVoice-source-{args.commit[:12]}/{name}")

        identity = json.loads(read("packaging/store-identity.json"))
        version = tomllib.loads(read("Cargo.toml").decode())["workspace"]["package"]["version"]
        if identity["store_id"] != PRODUCT or identity["package_family_name"] != FAMILY:
            raise ValueError("Wrong Store product")
        if version != args.version:
            raise ValueError("Source application version mismatch")
        files = app_files(read, args.package, audit, args.commit)
        rows = [json.loads(p.read_bytes()) for p in (args.app_licenses, args.auth_licenses)]
        count = notices(read, files, rows, args.sdk)
        for name in ("LICENSE", "NOTICE.md"):
            files[name] = read(name)
        files["PRIVACY.md"] = read("docs/PRIVACY.md")
        files["third-party/ARTWORK.md"] = read("crates/desktop/icons/ARTWORK.md")
        for name, size in (("StoreLogo.png", 50), ("Square44x44Logo.png", 44), ("Square150x150Logo.png", 150)):
            image = read("packaging/Assets/" + name)
            if image[:8] != b"\x89PNG\r\n\x1a\n" or struct.unpack(">II", image[16:24]) != (size, size):
                raise ValueError("Invalid Store image " + name)
            files["Assets/" + name] = image
    store = msix.store_version(version)
    url = f"https://github.com/Ghou133/DanmakuVoice/releases/download/store-v{store}/{SOURCE}"
    files["SOURCE-AVAILABILITY.txt"] = (
        f"DanmakuVoice {version}\nSource commit: {args.commit}\n"
        f"Complete corresponding source: {url}\nSHA-256: {report['zip_sha256']}\n"
    ).encode()
    files["AppxManifest.xml"] = msix.manifest(identity, version)
    check_files(files)
    return files, identity, {"commit": args.commit, "application": version, "msix_version": store,
                             "target": runtime.TARGET, "product": PRODUCT, "source_url": url,
                             "source_sha256": report["zip_sha256"], "third_party_crates": count,
                             "payload_files": len(files), "binaries": {name: msix.digest(files[name]) for name in BINS}}


def check_files(files):
    names = {check_msix.member_key(name) for name in files}
    if len(names) != len(files) or not all(files.values()):
        raise ValueError("Ambiguous or empty payload file")
    if {name for name in files if name.lower().endswith((".exe", ".dll"))} != BINS:
        raise ValueError("Unexpected native binaries")
    for name in files:
        if name.lower().endswith((".ps1", ".cmd", ".bat", ".pdb", ".sqlite3", ".msix", ".lnk", ".zip")):
            raise ValueError("Unexpected application content " + name)


def verify_bytes(path, files):
    """Reject anything other than the allowlist plus MakeAppx's two generated parts."""
    with ZipFile(path) as archive:
        entries = {unquote(n): n for n in archive.namelist()}
        if (len(entries) != len(archive.namelist()) or archive.testzip() is not None
                or set(entries) != set(files) | {"AppxBlockMap.xml", "[Content_Types].xml"}):
            raise ValueError("Unexpected package contents")
        for name, data in files.items():
            if archive.read(entries[name]) != data:
                raise ValueError("Packaged bytes differ: " + name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ("package", "source", "sdk", "fonts", "app-licenses", "auth-licenses"):
        parser.add_argument("--" + flag, required=True, type=Path)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--version", required=True)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--stage", type=Path)
    mode.add_argument("--verify", type=Path)
    args = parser.parse_args()
    if not re.fullmatch("[0-9a-f]{40}", args.commit):
        raise ValueError("Expected full clean commit")
    files, identity, summary = payload(args)
    if args.stage:
        args.stage.mkdir()
        for name, data in files.items():
            target = args.stage / msix.safe_member(name)
            target.parent.mkdir(parents=True, exist_ok=True)
            with target.open("xb") as stream:
                stream.write(data)
        return
    verify_bytes(args.verify, files)
    result = check_msix.preflight(args.verify, name=identity["name"], publisher=identity["publisher"],
                                  application_id="App", architecture="x64", minimum_version=PREVIOUS)
    if result["result"] != "pass" or result["identity"]["version"] != summary["msix_version"]:
        raise ValueError("Packaged app identity, architecture or version did not match")
    summary.update(version_order=result["version_order"], msix_sha256=sha(args.verify),
                   signed=False, installation_tested=False, store_submission_performed=False)
    print(encoded(summary).decode(), end="")


if __name__ == "__main__":
    main()
