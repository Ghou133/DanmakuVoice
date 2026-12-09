"""Resolve the ordinary Windows native target from an exact candidate source ZIP.

Requires Python 3.11+, an already installed Cargo toolchain, locally available
Git objects, and a disposable staging directory (allow several GB free).
Prefer the default TEMP or a short Windows staging path.
Runs Cargo metadata/tree only, never build scripts or an executable. An empty
Cargo home and the checksum-verified, staged ZIP alone supply the sources.
Exit 0 = verified locked offline native graph, not a rebuilt EXE or release.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
import zipfile

from qa_native_graph import BLOCK, PACKAGE_ROW, TARGET
from qa_native_msix import member_key
from qa_native_source_zip import Mismatch, SHA256, git_tree, check_archive

PACKAGE = "danmakuvoice-native"
NATIVE_MANIFEST = Path("crates/native-shell/Cargo.toml")
NATIVE_MAIN = Path("crates/native-shell/src/main.rs")
CRATE_PATH = "third-party/Rust/crate-archives/"
REQUIRED_PACKAGES = {PACKAGE, "danmakuvoice-desktop-core", "danmaku-native-scene", "eframe", "winit", "glow"}
MAX_VENDOR_BYTES = 4 * 1024**3
MAX_VENDOR_FILES = 150_000
MAX_FILE_BYTES = 256 * 1024**2
OTHER_WINDOWS_DEVICES = {"conin$", "conout$", "com0", "lpt0"}


def copy_checked(stream, path, size):
    if not 0 <= size <= MAX_FILE_BYTES:
        raise ValueError("member exceeds the staging bounds")
    path.parent.mkdir(parents=True, exist_ok=True)
    digest = hashlib.sha256()
    count = 0
    with path.open("xb") as output:
        while chunk := stream.read(128 * 1024):
            count += len(chunk)
            if count > size:
                raise ValueError("member exceeds its declared length")
            digest.update(chunk)
            output.write(chunk)
    if count != size:
        raise ValueError("member does not match its declared length")
    return digest.hexdigest()


def vendor_one(archive, target, expected_sha, budget):
    root = target.name + "/"
    hashes, seen = {}, set()
    target.mkdir()
    with tarfile.open(fileobj=archive, mode="r|gz") as crate:
        for item in crate:
            if not item.name.startswith(root):
                raise ValueError("crate member does not match its locked archive root")
            name = item.name[len(root):]
            folded = member_key(name)
            if not item.isfile() or item.issparse() or folded in seen or folded == ".cargo-checksum.json" or any(
                part.partition(".")[0].rstrip() in OTHER_WINDOWS_DEVICES for part in folded.split("/")
            ):
                raise ValueError("linked, duplicate, or special member in locked crate")
            seen.add(folded)
            budget[0] -= item.size
            budget[1] -= 1
            if item.size < 0 or min(budget) < 0:
                raise ValueError("vendor tree exceeds its staging limits")
            with crate.extractfile(item) as stream:
                hashes[name] = copy_checked(stream, target / name, item.size)
    if "Cargo.toml" not in hashes:
        raise ValueError("locked crate archive has no manifest")
    (target / ".cargo-checksum.json").write_text(
        json.dumps({"package": expected_sha, "files": hashes}), encoding="utf-8",
    )


def stage_inputs(stream, commit, tree, project, vendor):
    prefix = f"DanmakuVoice-source-{commit[:12]}/"
    vendor.mkdir()
    budget = [MAX_VENDOR_BYTES, MAX_VENDOR_FILES]
    with zipfile.ZipFile(stream) as bundle:
        # check_archive() already verified all project paths, ZIP headers and raw
        # file bytes. Stage the project and crate archives, not release extras.
        for name in tree:
            item = bundle.getinfo(prefix + name)
            with bundle.open(item) as source:
                copy_checked(source, project / name, item.file_size)
        resolver = bundle.read(prefix + "third-party/Rust/CRATE-RESOLVER-ARCHIVES.json")
        for row in json.loads(resolver.decode("utf-8-sig"))["archives"]:
            name = row["archive"]
            with bundle.open(prefix + CRATE_PATH + name) as compressed:
                vendor_one(compressed, vendor / name.removesuffix(".crate"), row["sha256"], budget)


def select_native(metadata, project):
    rows = [
        package for package in metadata["packages"]
        if package["name"] == PACKAGE and package["id"] in metadata["workspace_members"]
    ]
    if len(rows) != 1 or Path(metadata["workspace_root"]).resolve() != project.resolve():
        raise ValueError("expected the exact staged workspace and one native member")
    native = rows[0]
    if native.get("source") is not None or Path(native["manifest_path"]).resolve() != (project / NATIVE_MANIFEST).resolve():
        raise ValueError("native candidate is not the staged native-shell manifest")
    bins = [target for target in native["targets"] if "bin" in target["kind"]]
    if len(bins) != 1 or bins[0]["name"] != PACKAGE or bins[0].get("required-features") or (
        Path(bins[0]["src_path"]).resolve() != (project / NATIVE_MAIN).resolve()
    ):
        raise ValueError("expected the ordinary native-shell main binary")
    if native["features"].get("default"):
        raise ValueError("new default features require explicit audit before this path can pass")
    return native["version"]


def check_graph(rows, version):
    seen = set()
    feature_rows = set()
    for position, row in enumerate(rows):
        package, sep, features = row.rpartition("|")
        hit = PACKAGE_ROW.fullmatch(package)
        if not sep or not hit:
            raise ValueError("unrecognized Cargo dependency tree row")
        name, resolved_version = hit.groups()
        if position == 0 and (
            (name, resolved_version) != (PACKAGE, version) or features not in ("", "default")
        ):
            raise Mismatch("unexpected package/version or enabled native features in Cargo root")
        seen.add((name, resolved_version))
        enabled = ",".join(sorted(set(features.split(",")) - {""}))
        feature_rows.add(f"{name} {resolved_version}|{enabled}")
    names = {name for name, _ in seen}
    if not REQUIRED_PACKAGES <= names:
        raise Mismatch("expected native render/controller graph is missing")
    if "danmakuvoice" in names or any(BLOCK.fullmatch(name) for name in names):
        raise Mismatch("legacy desktop or embedded web engine present in native graph")
    canonical = "\n".join(f"{name} {resolved_version}" for name, resolved_version in sorted(seen))
    return len(seen), hashlib.sha256(canonical.encode()).hexdigest(), hashlib.sha256(
        "\n".join(sorted(feature_rows)).encode(),
    ).hexdigest()


def cargo_environment(directory, project, vendor):
    # Cargo also searches ancestors for configuration even with a fresh
    # CARGO_HOME; refuse such an input without reading its contents.
    for path in (project, *project.parents):
        for name in (".cargo/config", ".cargo/config.toml"):
            if os.path.lexists(path / name):
                raise ValueError("choose a staging root without ancestor Cargo configuration")
    home, tmp = directory / "cargo-home", directory / "runtime-temp"
    home.mkdir()
    tmp.mkdir()
    (home / "config.toml").write_text(
        '[net]\noffline = true\n[source.crates-io]\nreplace-with = "zip-input"\n'
        f'[source.zip-input]\ndirectory = {json.dumps(vendor.as_posix())}\n', encoding="utf-8",
    )
    # Carry only OS/process discovery and the already-installed rustup home;
    # do not pass arbitrary ambient Cargo overrides or service credentials.
    inherited = {
        "PATH", "PATHEXT", "SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "COMSPEC",
        "USERPROFILE", "HOME", "HOMEDRIVE", "HOMEPATH", "RUSTUP_HOME",
    }
    env = {key: os.environ[key] for key in inherited if key in os.environ}
    env.update(
        CARGO_HOME=str(home), CARGO_NET_OFFLINE="true", CARGO_TERM_COLOR="never",
        RUSTUP_AUTO_INSTALL="0", TEMP=str(tmp), TMP=str(tmp), TMPDIR=str(tmp),
    )
    return env


def manifest_graph(project, env, cargo_path):
    def cargo(command):
        result = subprocess.run(
            [cargo_path, *command], cwd=project, env=env,
            capture_output=True, check=False, timeout=120, encoding="utf-8", errors="strict",
        )
        if result.returncode:
            # Resolver stderr can contain local profile paths; print no raw diagnostics.
            raise ValueError(f"pinned offline cargo {command[0]} failed ({result.returncode})")
        return result.stdout

    common = ["--manifest-path", str(project / NATIVE_MANIFEST), "--locked", "--offline"]
    metadata = json.loads(cargo(["metadata", *common, "--no-deps", "--format-version=1"]))
    version = select_native(metadata, project)
    graph = cargo([
        "tree", *common, "-p", PACKAGE, "--target", TARGET, "--edges", "normal,build",
        "--prefix", "none", "--format", "{p}|{f}", "--color", "never",
    ])
    count, digest, features_digest = check_graph(graph.splitlines(), version)
    return version, count, digest, features_digest


def verify(path, commit, pin, repo, stage_parent):
    if not SHA256.fullmatch(pin):
        raise ValueError("use an external lowercase SHA-256 pin for the source ZIP")
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or getattr(info, "st_file_attributes", 0) & 0x400:
        raise ValueError("expected an ordinary ZIP file")
    cargo = shutil.which("cargo")
    if not cargo:
        raise ValueError("offline Cargo toolchain is not available")
    tree = git_tree(repo, commit)
    with path.open("rb") as stream:
        opened = os.fstat(stream.fileno())
        source = check_archive(stream, commit=commit, tree=tree)
        stream.seek(0)
        if hashlib.file_digest(stream, "sha256").hexdigest() != pin:
            raise Mismatch("exact source ZIP differs from the external SHA-256 pin")
        with TemporaryDirectory(prefix="dv-rebuild-", dir=stage_parent) as temp:
            directory = Path(temp).resolve()
            project, vendor = directory / "project", directory / "vendor"
            env = cargo_environment(directory, project, vendor)
            stage_inputs(stream, commit, tree, project, vendor)
            after = os.fstat(stream.fileno())
            stream.seek(0)
            if ((opened.st_size, opened.st_mtime_ns) != (after.st_size, after.st_mtime_ns)
                    or hashlib.file_digest(stream, "sha256").hexdigest() != pin):
                raise ValueError("source ZIP changed during staging")
            version, count, digest, features_digest = manifest_graph(project, env, cargo)
    return {
        "schema": 1, "result": "native-locked-offline-graph-verified",
        "source_commit": commit, "source_zip_sha256": pin, **source,
        "package": PACKAGE, "binary": PACKAGE, "manifest": NATIVE_MANIFEST.as_posix(),
        "version": version, "target": TARGET,
        "cargo_features": {"default_policy": True, "explicit": [], "observed_nondefault": []},
        "dependency_edges": "normal,build", "name_version_pairs": count,
        "sorted_name_version_sha256": digest, "sorted_observed_feature_rows_sha256": features_digest,
        "rebuild_performed": False,
        "store_readiness_verified": False,
        "not_verified": ["binary rebuild or bit reproduction", "license clearance", "installation or Store"],
    }


def main(argv=None):
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("source_zip", type=Path)
    cli.add_argument("--commit", required=True)
    cli.add_argument("--zip-sha256", required=True, help="independently obtained SHA-256 of the exact source ZIP")
    cli.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[1])
    cli.add_argument("--stage-parent", type=Path)
    args = cli.parse_args(argv)
    try:
        report = verify(args.source_zip, args.commit, args.zip_sha256, args.repo, args.stage_parent)
    except Mismatch as error:
        report, code = {"result": "mismatch", "reason": str(error)}, 1
    except (OSError, ValueError, RuntimeError, TypeError, KeyError, EOFError, subprocess.SubprocessError,
            zipfile.BadZipFile, tarfile.TarError) as error:
        # Do not surface implicit host paths through library exception messages.
        if getattr(error, "winerror", None) == 206:
            reason = "Windows staging path is too long; use the default TEMP or a shorter --stage-parent"
        else:
            reason = str(error) if type(error) is ValueError else type(error).__name__
        report, code = {"result": "inconclusive", "reason": reason}, 2
    else:
        code = 0
    print(json.dumps(report, sort_keys=True))
    return code


if __name__ == "__main__":
    sys.exit(main())
