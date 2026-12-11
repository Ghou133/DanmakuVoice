"""Reject known embedded-web desktop dependencies in a Windows candidate's Cargo graph.

Read-only, offline and locked. This does not inspect a PE or run the application.
Exit 0: graph passed; 1: forbidden dependencies; 2: check could not run.
"""
import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

TARGET = "x86_64-pc-windows-msvc"
TARGETS = (TARGET, "x86_64-pc-windows-gnu")
PACKAGE_NAME = re.compile(r"[A-Za-z0-9_-]+")
# Parse Cargo's {p}; never report absolute source/cache/worktree paths.
PACKAGE_ROW = re.compile(r"([A-Za-z0-9_-]+) v([0-9][0-9A-Za-z.+-]*)(?: .*|)$")
BLOCK = re.compile(r"(?:tauri(?:-.*)?|wry|webview2(?:-.*)?|webview2_sys|webview2_com(?:_sys)?)$")


class Inconclusive(ValueError):
    """An incomplete run is not a passing dependency check."""


def cargo(args, root):
    run = subprocess.run(["cargo", *args], cwd=root,
                         capture_output=True, encoding="utf-8", errors="replace", env={**os.environ, "RUSTUP_AUTO_INSTALL": "0"})
    if run.returncode:
        # Do not dump resolver diagnostics that may contain local URLs or paths.
        raise Inconclusive(f"cargo {args[0]} exited {run.returncode}; verify the lockfile, package and offline cache")
    return run.stdout


def check(manifest, package, binary, features=(), no_default=False, *, auth_dll=False, target=TARGET):
    if target not in TARGETS:
        raise Inconclusive("unsupported Windows target")
    manifest = Path(manifest).resolve(strict=True)
    if not PACKAGE_NAME.fullmatch(package) or not PACKAGE_NAME.fullmatch(binary):
        raise Inconclusive("invalid workspace package or binary name")
    common = ["--manifest-path", str(manifest), "--locked", "--offline"]
    meta = json.loads(cargo(["metadata", *common, "--no-deps", "--format-version=1"], manifest.parent))
    members = [p for p in meta["packages"] if p["id"] in meta["workspace_members"] and p["name"] == package]
    if len(members) != 1:
        raise Inconclusive("package is not a unique workspace member")
    if auth_dll and (package, binary) != ("danmakuvoice-doubao-auth-window", "danmakuvoice_doubao_auth_window"):
        raise Inconclusive("unexpected auth DLL identity")
    kind = "cdylib" if auth_dll else "bin"
    targets = [t for t in members[0]["targets"] if kind in t["kind"] and t["name"] == binary]
    if len(targets) != 1:
        raise Inconclusive("named binary target is absent; library-only checks cannot pass")
    args = ["tree", *common, "--package", package, "--target", target,
            "--edges", "normal,no-proc-macro", "--prefix", "none", "--color", "never", "--format", "{p}|{f}"]
    if no_default:
        args.append("--no-default-features")
    for feature in features:
        args += ["--features", feature]
    rows = cargo(args, manifest.parent).splitlines()
    seen = set()
    for i, row in enumerate(rows):
        identifier, sep, feature_text = row.rpartition("|")
        match = PACKAGE_ROW.fullmatch(identifier)
        if not sep or not match:
            raise Inconclusive("unrecognized Cargo tree row")
        name, version = match.groups()
        if i == 0:
            if name != package:
                raise Inconclusive("unexpected tree root")
            enabled = set(feature_text.split(","))
            if set(targets[0].get("required-features", [])) - enabled:
                raise Inconclusive("selected binary is disabled by its required features")
        seen.add((name, version))
    if not seen:
        raise Inconclusive("empty dependency tree")
    hits = sorted(f"{name} {ver}" for name, ver in seen if BLOCK.fullmatch(name))
    if auth_dll:
        allowed = {"wry", "webview2-com", "webview2-com-sys"}
        unexpected = [hit for hit in hits if hit.split()[0] not in allowed]
        return {"scope": "on-demand-auth-dll-windows-normal-graph", "target": target,
                "dll": binary + ".dll", "dependencies": sorted(f"{name} {ver}" for name, ver in seen),
                "web_dependencies": hits, "blocked": unexpected, "result": "rejected" if unexpected else "inventoried"}
    return {"schema": 1, "scope": "cargo-windows-normal-dependency-graph", "target": target,
            "package": package, "binary": binary, "default_features": not no_default,
            "features": list(features), "name_version_pairs": len(seen), "blocked": hits,
            "result": "rejected" if hits else "pass"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", default=TARGET, choices=TARGETS)
    parser.add_argument("--manifest-path", default="Cargo.toml")
    parser.add_argument("--package", required=True)
    parser.add_argument("--bin", required=True)
    parser.add_argument("--features", action="append", default=[])
    parser.add_argument("--no-default-features", action="store_true")
    args = parser.parse_args()
    try:
        result = check(args.manifest_path, args.package, args.bin, args.features, args.no_default_features, target=args.target)
    except (ValueError, OSError, KeyError, TypeError) as err:
        # Other unexpected failures must also never produce a pass.
        print(json.dumps({"result": "inconclusive",
                          "reason": str(err) if isinstance(err, Inconclusive) else type(err).__name__}))
        return 2
    print(json.dumps(result, sort_keys=True))
    return 1 if result["blocked"] else 0


if __name__ == "__main__":
    sys.exit(main())
