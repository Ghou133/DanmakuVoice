"""Offline, matched-source A/B of the real engine's in-memory archive (Python 3.11+)."""

import argparse
import hashlib
import io
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import tomllib
import zipfile
from pathlib import Path, PurePosixPath


ROOT = Path(__file__).resolve().parents[2]
LEGACY_MEMBERS = ("crates/desktop", "crates/engine")
HISTORY = "crates/engine/src/live_history.rs"
TEST = "live_history::offline_history_perf::synthetic_history"
PREFIX = "DV_HISTORY_JSON "
SCENARIOS = {
    "repeated-viewers": "history_probe.rs",
    "unique-rotation": "history_rotation_probe.rs",
    "viewer-keys": "history_key_probe.rs",
    "room-retirement": "history_room_retirement_probe.rs",
    "broadcast-rotation": "history_broadcast_rotation_probe.rs",
}


def command(args, cwd, env):
    return subprocess.run(args, cwd=cwd, env=env, stdout=subprocess.PIPE, check=True).stdout


def supported_baseline(manifest):
    workspace = tomllib.loads(manifest.decode("utf-8")).get("workspace", {})
    members = workspace.get("members", []) if isinstance(workspace, dict) else []
    return (isinstance(members, list)
            and all(isinstance(member, str) for member in members)
            and tuple(sorted(members)) == LEGACY_MEMBERS)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", default="ff2747b5bf40dc2666fde36343b77f6155193dc6",
                        help="local revision with the legacy two-member workspace (default: original main)")
    parser.add_argument("--baseline-module", help="optional local revision of live_history.rs only; both builds still use the same legacy host workspace")
    parser.add_argument("--scenario", choices=SCENARIOS, default="repeated-viewers",
                        help="unique-rotation ingests single-message viewers and rotates to a new broadcast")
    parser.add_argument("--events", type=int, default=100_000)
    parser.add_argument("--queries", type=int, default=40)
    parser.add_argument("--pairs", type=int, default=6)
    parser.add_argument("--output", type=Path, help="optional new JSON file; never overwritten")
    args = parser.parse_args()
    if not 10_000 <= args.events <= 1_000_000 or not 1 <= args.queries <= 1000 or not 1 <= args.pairs <= 40:
        parser.error("events: 10000..1000000; queries: 1..1000; pairs: 1..40")
    if args.output and args.output.exists():
        parser.error("output exists; choose a new path")
    env = {**os.environ, "CARGO_NET_OFFLINE": "true", "DV_HISTORY_N": str(args.events),
           "DV_HISTORY_ROUNDS": str(args.queries)}
    # A build label cannot identify a result if a different target/flags was injected.
    # Use the project's pinned toolchain, host target and the same static CRT flags.
    for key in ("RUSTUP_TOOLCHAIN", "CARGO_BUILD_TARGET", "CARGO_ENCODED_RUSTFLAGS"):
        env.pop(key, None)
    env["RUSTFLAGS"] = "-C target-feature=+crt-static" if sys.platform == "win32" else ""
    revision = command(["git", "rev-parse", "--verify", "--end-of-options", args.baseline + "^{commit}"], ROOT, env).decode().strip()
    try:
        manifest = command(["git", "show", f"{revision}:Cargo.toml"], ROOT, env)
        if not supported_baseline(manifest):
            parser.error("--baseline requires the legacy workspace with only crates/desktop and crates/engine")
    except (ValueError, subprocess.CalledProcessError):
        parser.error("--baseline must have a valid local Cargo.toml")
    source = command(["git", "archive", "--format=zip", revision, "--", "Cargo.toml", "Cargo.lock",
        "rust-toolchain.toml", "crates/engine", "crates/desktop/Cargo.toml",
        "crates/desktop/build.rs", "crates/desktop/src/main.rs"], ROOT, env)
    target = ROOT / "target" / "native-history-perf"
    target.mkdir(parents=True, exist_ok=True)
    probe = Path(__file__).with_name(SCENARIOS[args.scenario]).read_bytes()
    env["CARGO_TARGET_DIR"] = str(target / "build")
    rows = {"baseline": [], "candidate": []}
    with tempfile.TemporaryDirectory(prefix="run-", dir=target) as temp:
        scratch = Path(temp)
        with zipfile.ZipFile(io.BytesIO(source)) as bundle:
            for item in bundle.infolist():
                path = PurePosixPath(item.filename)
                if path.is_absolute() or ".." in path.parts or "\\" in item.filename or ":" in item.filename:
                    raise ValueError("invalid Git archive entry")
            bundle.extractall(scratch)
        module = scratch / HISTORY
        module_revision = revision
        if args.baseline_module:
            module_revision = command(["git", "rev-parse", "--verify", "--end-of-options",
                                       args.baseline_module + "^{commit}"], ROOT, env).decode().strip()
        versions = {"baseline": (module.read_bytes() if module_revision == revision else
                                 command(["git", "show", f"{module_revision}:{HISTORY}"], ROOT, env)),
                    "candidate": (ROOT / HISTORY).read_bytes()}
        builds = {}
        for tag, code in versions.items():
            # Only the temporary copy receives instrumentation. Both builds use the
            # same manifest, lockfile, Rust sources, features, fixture and flags.
            module.write_bytes(code + b"\n" + probe)
            cargo = ["cargo", "test", "--locked", "--offline", "--release", "-p",
                     "danmakuvoice-engine", "--lib", "--no-run", "--message-format=json-render-diagnostics"]
            artifacts = [json.loads(line) for line in command(cargo, scratch, env).splitlines()]
            programs = [Path(m["executable"]) for m in artifacts if m.get("reason") == "compiler-artifact"
                        and m.get("executable") and m["target"]["name"] == "danmakuvoice_engine"]
            if len(programs) != 1:
                raise RuntimeError("expected one engine test executable")
            exe = scratch / (tag + programs[0].suffix)
            shutil.copy2(programs[0], exe)
            builds[tag] = exe
        for pair in range(args.pairs):
            for tag in (("baseline", "candidate") if pair % 2 == 0 else ("candidate", "baseline")):
                raw = command([str(builds[tag]), TEST, "--exact", "--ignored", "--nocapture",
                               "--test-threads=1"], scratch, env)
                matches = [line.split(PREFIX.encode(), 1)[1] for line in raw.splitlines() if PREFIX.encode() in line]
                if len(matches) != 1 or b"1 passed" not in raw:
                    raise RuntimeError(f"{tag}: fixture/test did not produce one successful measurement")
                result = json.loads(matches[0])
                if (args.scenario in {"room-retirement", "broadcast-rotation"} and tag == "candidate"
                        and result["lock_available_while_first_old_message_is_retiring"] != 1):
                    raise RuntimeError("candidate still locks readers out during retired-room destruction")
                rows[tag].append(result)
        rustc = command(["rustc", "-Vv"], scratch, env).decode().splitlines()
        cargo_version = command(["cargo", "-V"], scratch, env).decode().strip()
    medians = {tag: {k: statistics.median([r[k] for r in results]) for k, v in results[0].items()
                     if isinstance(v, (int, float))} for tag, results in rows.items()}
    report = {
        "scope": "Synthetic in-process archive ONLY. Not whole-app latency, RSS, real chat, GPU or soak.",
        "scenario": args.scenario,
        "host_workspace_commit": revision, "baseline_commit": module_revision, "source_sha256": {k: hashlib.sha256(v).hexdigest() for k, v in versions.items()},
        "workload_sha256": hashlib.sha256(probe).hexdigest(), "rustc": rustc, "cargo": cargo_version,
        "os": [platform.system(), platform.release(), platform.version(), platform.machine()],
        "logical_cpus": os.cpu_count(), "rustflags": env["RUSTFLAGS"], "profile": "release",
        "per_process_results": rows, "median": medians,
    }
    encoded = json.dumps(report, indent=2, ensure_ascii=False) + "\n"
    if args.output:
        with args.output.open("x", encoding="utf-8", newline="\n") as out:
            out.write(encoded)
    else:
        print(encoded, end="")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
