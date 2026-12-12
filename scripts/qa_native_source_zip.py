"""Verify a clean native-candidate source ZIP against an explicit local Git commit.

Read-only: no extraction, application launch, Cargo, downloads, packaging or
submission. Exit 0 certifies this archive's source inputs only, not EXE
provenance, native-only dependency selection, licenses, or Store readiness.
Exit 1 means a complete match was not demonstrated; exit 2 means unreadable
or unsupported input. Use with the original ZIP from package-source.ps1.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import struct
import subprocess
import sys
import tomllib
import zipfile

from qa_native_msix import bounded_members, central_directory, member_key
from source_inventory import PREFIXES, PRIVATE, ROOT_FILES


MAX_TOTAL = 1024 * 1024 * 1024
MAX_METADATA = 4 * 1024 * 1024
SUPPLEMENTS = "third-party/license-supplements/"
RUST = "third-party/Rust/"
FFMPEG = "third-party/FFmpeg/"
EMBEDDED = "crates/desktop/embedded/ffmpeg.exe"
EMBEDDED_SHA = "8fb7ecc11f4f7a441ae7075a81c984289250b166e78dedf51900bbeb1a96ef4d"
DECODER_MATERIALS = {
    FFMPEG + "ffmpeg-9.0.2.tar.xz": "8c3850283eb25fa026482078a04051e0be17347b09ef81a0849bec15a96e002e",
    FFMPEG + "COPYING.LGPLv2.1": "246041b6ecf9bc32d718a62c57877c78b5eb397b6467e74ed7ae2626ab189c30",
    FFMPEG + "LICENSE.md": "2e1d16c72fd74e12063776371da757322f8b77589386532f4fd8634bde7de1af",
}
COMMIT_FILE = "SOURCE-COMMIT.txt"
BUILD_INDEX = RUST + "CRATE-ARCHIVES.json"
RESOLVER_INDEX = RUST + "CRATE-RESOLVER-ARCHIVES.json"
SUPPLEMENT_INDEX = SUPPLEMENTS + "manifest.json"
GENERATED = {COMMIT_FILE, BUILD_INDEX, RESOLVER_INDEX, *DECODER_MATERIALS}
REQUIRED = {
    "Cargo.toml", "Cargo.lock", "LICENSE", "NOTICE.md", EMBEDDED, SUPPLEMENT_INDEX,
    "crates/native-shell/Cargo.toml", "crates/native-scene/Cargo.toml",
    "scripts/build-minimal-ffmpeg-wsl.sh",
    "scripts/build-from-source.ps1", "scripts/write-native-preview.ps1", "scripts/native-release-flags.ps1",
    "scripts/source_inventory.py",
}
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"
SHA1 = re.compile("[0-9a-f]{40}")
SHA256 = re.compile("[0-9a-f]{64}")
CRATE_NAME = re.compile("[A-Za-z0-9_-]+")
CRATE_VERSION = re.compile("[0-9][0-9A-Za-z.+-]*")
SUPPLEMENT_NAME = re.compile("[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+")


class Mismatch(ValueError):
    pass


def git_tree(root, commit):
    if not SHA1.fullmatch(commit):
        raise ValueError("use a full lowercase Git commit ID")
    env = dict(os.environ, GIT_NO_LAZY_FETCH="1", GIT_TERMINAL_PROMPT="0")

    def git(*args):
        result = subprocess.run(
            ["git", "--no-replace-objects", "-c", "protocol.allow=never", "-C", str(root), *args],
            capture_output=True, check=False, env=env,
        )
        if result.returncode:
            raise ValueError("requested commit or Git tree is unavailable offline")
        return result.stdout

    if git("cat-file", "-t", commit).strip() != b"commit":
        raise ValueError("expected a Git commit, not another object")
    tree, seen = {}, set()
    records = git("ls-tree", "-r", "-z", "--full-tree", commit).split(b"\0")
    if records[-1] or len(records) > 4096:
        raise ValueError("unsupported Git tree size or format")
    for record in records[:-1]:
        header, name = record.split(b"\t", 1)
        mode, kind, oid = header.decode("ascii").split()
        name = name.decode("utf-8")
        folded = member_key(name)
        if kind != "blob" or mode not in ("100644", "100755") or not SHA1.fullmatch(oid):
            raise ValueError("expected regular Git blobs only")
        if folded in seen or PRIVATE.search(name) or not (
            name in ROOT_FILES or name.startswith((*PREFIXES, SUPPLEMENTS))
        ):
            raise ValueError("Git tree contains an unsafe, ambiguous or unreviewed source path")
        seen.add(folded)
        tree[name] = oid
    if not REQUIRED <= tree.keys():
        raise ValueError("expected candidate source and policy files in the Git tree")
    return tree


def json_members(data):
    def unique_pairs(pairs):
        result = {}
        for key, value in pairs:
            if key in result:
                raise ValueError("duplicate JSON metadata key")
            result[key] = value
        return result

    return json.loads(data.decode("utf-8-sig"), object_pairs_hook=unique_pairs)


def archive_name(name, version):
    if not isinstance(name, str) or not isinstance(version, str) or not (
        CRATE_NAME.fullmatch(name) and CRATE_VERSION.fullmatch(version)
    ):
        raise ValueError("invalid locked crate identity")
    return f"{name}-{version}.crate"


def lock_index(data):
    lock = tomllib.loads(data.decode("utf-8-sig"))["package"]
    expected = {}
    for row in lock:
        owner = row.get("source")
        if owner is None:
            continue  # Path dependencies are verified as Git blobs.
        if owner != CRATES_IO:
            raise ValueError("non-crates.io lockfile dependencies require a separate audit")
        filename = archive_name(row["name"], row["version"])
        sha = row["checksum"]
        if filename in expected or not SHA256.fullmatch(sha):
            raise ValueError("invalid or duplicate lockfile checksum")
        expected[filename] = sha
    if not expected or len({n.casefold() for n in expected}) != len(expected):
        raise ValueError("empty or case-ambiguous lockfile inventory")
    return expected


def check_crate_index(data, locked, *, complete):
    manifest = json_members(data)
    rows = manifest["archives"]
    if not isinstance(rows, list) or not rows or (complete and manifest.get("schemaVersion") != 1):
        raise Mismatch("invalid crate index")
    seen = set()
    for row in rows:
        name = archive_name(row["name"], row["version"])
        if (name in seen or name not in locked or row["archive"] != name
                or row["sha256"] != locked[name]):
            raise Mismatch("unexpected or misidentified locked crate")
        seen.add(name)
    if complete and seen != locked.keys():
        raise Mismatch("resolver index does not cover the full lockfile")
    return len(seen)


def digest_member(archive, item, *, metadata=False):
    """Read the logical ZIP member once and check complete length and CRC."""
    if metadata and item.file_size > MAX_METADATA:
        raise ValueError("metadata is outside the bounded verify scope")
    sha1 = hashlib.sha1(usedforsecurity=False)
    sha1.update(f"blob {item.file_size}\0".encode("ascii"))
    sha256 = hashlib.sha256()
    raw = bytearray() if metadata else None
    count = 0
    with archive.open(item) as stream:
        while chunk := stream.read(128 * 1024):
            count += len(chunk)
            if count > item.file_size:
                raise ValueError("ZIP member exceeds its declared size")
            if raw is not None:
                raw.extend(chunk)
            sha1.update(chunk)
            sha256.update(chunk)
    if count != item.file_size:
        raise ValueError("ZIP member does not match its declared size")
    return sha1.hexdigest(), sha256.hexdigest(), raw


def check_archive(stream, *, commit, tree):
    count, directory_offset = central_directory(stream)
    metadata = {COMMIT_FILE, "Cargo.lock", BUILD_INDEX, RESOLVER_INDEX, SUPPLEMENT_INDEX}
    prefix = f"DanmakuVoice-source-{commit[:12]}/"
    with zipfile.ZipFile(stream) as archive:
        members = {}
        # package-source.ps1 writes regular file entries only. Reject directory
        # entries (including undeclared empty directories) instead of ignoring them.
        for item in bounded_members(archive, count, directory_offset).values():
            if item.is_dir() or not item.filename.startswith(prefix):
                raise Mismatch("clean source ZIP has an unexpected root or directory entry")
            members[item.filename[len(prefix):]] = item
        if sum(item.file_size for item in members.values()) > MAX_TOTAL:
            raise ValueError("source bytes are outside the bounded verify scope")

        # Prove the archived Cargo.lock is the requested Git blob before trusting
        # it as the expected crate inventory; do not read unlisted member bodies.
        if not (tree.keys() | GENERATED) <= members.keys():
            raise Mismatch("ZIP omits required tracked source or source materials")
        oid, lock_sha, lock_bytes = digest_member(archive, members["Cargo.lock"], metadata=True)
        if oid != tree["Cargo.lock"]:
            raise Mismatch("Cargo.lock differs from the Git commit")
        locked = lock_index(lock_bytes)
        crates = {RUST + "crate-archives/" + name: sha for name, sha in locked.items()}
        expected = tree.keys() | GENERATED | crates.keys()
        if members.keys() != expected:
            raise Mismatch("ZIP has unlisted files or omits expected crate archives")

        raw, hashes = {}, {}
        for name, item in members.items():
            if name == "Cargo.lock":
                continue
            oid, sha, data = digest_member(archive, item, metadata=name in metadata)
            if name in tree and oid != tree[name]:
                raise Mismatch(f"tracked bytes differ: {name}")
            pinned = crates.get(name) or DECODER_MATERIALS.get(name)
            if name == EMBEDDED:
                pinned = EMBEDDED_SHA
            if pinned is not None and sha != pinned:
                raise Mismatch("locked Rust source or pinned decoder material differs")
            if name in REQUIRED and item.file_size == 0:
                raise Mismatch("required tracked source or license material is empty")
            hashes[name] = sha
            if data is not None:
                raw[name] = data

        provenance = raw[COMMIT_FILE].decode("utf-8-sig").splitlines()
        commit_claims = [line for line in provenance if line.startswith("DanmakuVoice source commit:")]
        if commit_claims != [f"DanmakuVoice source commit: {commit}"] or any(
            line.startswith(("Development snapshot:", "Working-tree snapshot SHA-256:"))
            for line in provenance
        ):
            raise Mismatch("source provenance does not identify this single clean commit")

        supplements = json_members(raw[SUPPLEMENT_INDEX])
        if supplements.get("schemaVersion") != 1 or not isinstance(supplements["entries"], list):
            raise ValueError("unsupported pinned license supplement index")
        covered = {SUPPLEMENT_INDEX}
        for entry in supplements["entries"]:
            for row in entry["files"]:
                if not SUPPLEMENT_NAME.fullmatch(row["path"]):
                    raise ValueError("invalid pinned license supplement path")
                name = SUPPLEMENTS + row["path"]
                if name == SUPPLEMENT_INDEX or hashes.get(name) != row["sha256"].lower():
                    raise Mismatch("license supplement differs from its pinned SHA-256")
                covered.add(name)
        if {name for name in tree if name.startswith(SUPPLEMENTS)} != covered:
            raise Mismatch("tracked license supplements and pinned index do not cover the same files")
        check_crate_index(raw[RESOLVER_INDEX], locked, complete=True)
        build_index_count = check_crate_index(raw[BUILD_INDEX], locked, complete=False)
    return {
        "cargo_lock_sha256": lock_sha,
        "tracked_git_blobs": len(tree),
        "locked_crate_archives": len(crates),
        "declared_windows_build_index_entries": build_index_count,
        "pinned_decoder_source_materials": len(DECODER_MATERIALS),
        "pinned_license_supplements": len(covered) - 1,
    }


def check(path, root, commit):
    tree = git_tree(root, commit)
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or getattr(info, "st_file_attributes", 0) & 0x400:
        raise ValueError("expected a regular ZIP input")
    with path.open("rb") as stream:
        opened = os.fstat(stream.fileno())
        if not stat.S_ISREG(opened.st_mode):
            raise ValueError("expected an ordinary ZIP file")
        # Binding the report to a hash of the checked bytes is useful only if
        # the file did not change during inspection.
        result = check_archive(stream, commit=commit, tree=tree)
        stream.seek(0)
        result["zip_sha256"] = hashlib.file_digest(stream, "sha256").hexdigest()
        after = os.fstat(stream.fileno())
        if (opened.st_size, opened.st_mtime_ns) != (after.st_size, after.st_mtime_ns):
            raise ValueError("input changed during verification")
    return {
        "schema": 1,
        "result": "exact-source-inputs-verified",
        "scope": "clean-source-ZIP-only",
        "source_commit": commit,
        "store_readiness_verified": False,
        **result,
        "not_verified": [
            "matching an executable or reproducible build",
            "native-only selection in the declared Windows build index",
            "license adequacy or Store readiness",
        ],
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source_zip", type=Path)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--commit", required=True)
    args = parser.parse_args(argv)
    try:
        report = check(args.source_zip, args.repo, args.commit)
    except Mismatch as error:
        report, code = {"result": "mismatch", "reason": str(error)}, 1
    except (OSError, ValueError, KeyError, TypeError, RuntimeError, AttributeError,
            struct.error, zipfile.BadZipFile) as error:
        # Do not expose implicit local OS paths or JSON/TOML content.
        report, code = {"result": "inconclusive", "reason": type(error).__name__}, 2
    else:
        code = 0
    print(json.dumps(report, sort_keys=True))
    return code


if __name__ == "__main__":
    sys.exit(main())
