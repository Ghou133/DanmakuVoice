r"""Run all 27 scenarios, one fresh process and profile per 72-second sample.

python -B run-resident-matrix.py --before A.exe --after B.exe --out D:\qa\matrix
Add --daily for the five common small-room cases. This retains all per-trial
checks and the same AB BA AB order. Daily results are labelled separately.
Add --resume to recheck previously completed trials before continuing. Each
scenario runs AB BA AB. A focus interruption keeps the full failed attempt,
including any partial HWND trace. The next attempt starts a new process.
Unexpected application, counter, and validation failures stop the driver.
"""
import argparse
import datetime as dt
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import time

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
compare = runpy.run_path(str(HERE / "compare-resident.py"))
ev = compare["ev"]
require = ev.require
ORDER = ("a1", "b1", "b2", "a2", "a3", "b3")
SCENES = [f"{s}-{k}-{d}" for s in ("min", "tray", "beside", "covered")
          for d in ("off", "on") for k in ("stream", "burst", "idle")] + compare["FRONT"]
DAILY = compare["DAILY"]
require(sorted(SCENES) == sorted(compare["SUITES"]["Full"]), "incomplete design")


def stamp():
    return dt.datetime.now(dt.timezone.utc).isoformat()


def journal(root, event, **values):
    line = json.dumps(dict(utc=stamp(), event=event, **values), allow_nan=False)
    with (root / "journal.jsonl").open("a", encoding="utf8") as f:
        f.write(line + "\n")
        f.flush()
        os.fsync(f.fileno())
    print(line, flush=True)


def append_result(root, scene, slot, path, audit):
    journal(root, "accepted", scene=scene, slot=slot, folder=path.name,
            digest=audit["raw_sha256"], binary=audit["binary"], mode=audit["mode"])


def read_attempts(path):
    runs = list(path.glob("run-*/actions.jsonl"))
    return list(compare["metrics"].records(runs[0])) if len(runs) == 1 else []


def lost_focus(trace, scene):
    """Only a documented focus interruption allows automatic retry."""
    if any(e["kind"] == "forced-test-cleanup" for e in trace):
        return False
    if not trace or trace[-1]["kind"] != "exit" or trace[-1]["details"] != 0:
        return False
    failures = [e["details"] for e in trace if e["kind"] == "failed"]
    if len(failures) != 1:
        return False
    cause = failures[0]
    if "Foreground transfer during " + scene in cause:
        return any(e["kind"] == "interrupted" and e["details"]["name"] == scene for e in trace)
    if any(msg in cause for msg in ("Cannot confirm foreground ownership",
                                   "Foreground or coverage mismatch",
                                   "The lake must be in front before transferring")):
        return True
    if "Initial window state incorrect for " + scene in cause:
        state, _, output = scene.split("-")
        try:
            details = json.loads(cause[cause.index("{"):])
            main = details["main"]
            child = details["overlay"]
            return (main["foreground"] is False and details["peer"] is False
                    and main["iconic"] is (state == "min") and main["visible"] is (state != "tray")
                    and bool(child) == (output == "on")
                    and (not child or (child["visible"] and not child["iconic"] and not child["foreground"])))
        except (KeyError, ValueError, TypeError):
            return False
    return False


def check(root, scene, folder, binary, scripts):
    path = root / folder
    rows, window, audit = compare["validate"](path, False, scene)
    require(audit["binary"] == binary and audit["plan"]["scripts"] == scripts,
            f"{folder}: driver or binary changed")
    opts = audit["plan"]["options"]
    require(opts["duration"] == 72 and opts["warmup"] == 7, "incorrect timing")
    require(len(rows) == 1 and rows[0]["name"] == scene, "wrong scenario")
    audit["mode"] = [rows[0]["display_mode"], rows[0]["dpi"]]
    return audit, window


def accepted(root, specs):
    records = {}
    previous = None
    mode = None
    for e in compare["metrics"].records(root / "journal.jsonl"):
        if e["event"] != "accepted":
            continue
        scene, slot = e["scene"], e["slot"]
        require((scene, slot) == schedule(specs["scenes"])[len(records)], "unexpected trial order")
        folder = e["folder"]
        require(Path(folder).name == folder and folder.startswith(scene + "-" + slot + "-"),
                "unexpected attempt folder")
        audit, window = check(root, scene, folder, specs["binaries"][slot[0]], specs["scripts"])
        require(e["digest"] == audit["raw_sha256"] and e["binary"] == audit["binary"],
                f"{folder}: previously accepted data changed")
        require(audit["mode"] == e["mode"] and mode in (None, e["mode"]), "display changed")
        mode = e["mode"]
        require(not previous or previous < window[0], "overlapping runs")
        previous = window[1]
        records[scene, slot] = root / folder
    return records


def schedule(scenes=SCENES):
    require(scenes in (SCENES, DAILY), "unexpected trial design")
    return [(scene, slot) for scene in scenes for slot in ORDER]


def validate_matrix(results, scenes=SCENES):
    require(scenes in (SCENES, DAILY), "unexpected trial design")
    require([r["scope"] for r in results] == scenes, "missing or reordered scenario")
    modes = {(r["display_mode"], r["dpi"]) for test in results for r in test["measurements"]}
    require(len(modes) == 1, "display mode or DPI changed across runs")
    binaries, scripts, previous = {}, None, None
    for scene, r in zip(scenes, results, strict=True):
        require(not r["pilot"] and len(r["measurements"]) == len(r["evidence"]) == len(ORDER),
                f"{scene}: wrong trial count")
        require("".join(e[2] for e in r["sequence"]) == "ABBAAB", "incorrect order")
        for start, stop, _ in r["sequence"]:
            require((not previous or previous < start) and start < stop, "overlapping trials")
            previous = stop
        for e in r["evidence"]:
            require(e["binary"] == binaries.setdefault(e["variant"], e["binary"]),
                    "binary changed across scenarios")
            if scripts is None:
                scripts = e["plan"]["scripts"]
            require(scripts == e["plan"]["scripts"], "drivers changed")
            opts = e["plan"]["options"]
            require(opts["suite"] == scene and not opts["only"] and opts["phases"] == [scene]
                    and opts["duration"] == 72 and opts["warmup"] == 7, "incorrect plan")
    require(len(set(binaries.values())) == 2, "two different binaries required")


def publish(root, records, out, scenes=SCENES):
    require(list(records) == schedule(scenes), "incomplete or unordered design")
    out.mkdir(exist_ok=False)
    by_scene = []
    for name in scenes:
        pairs = [(records[name, f"a{i}"], records[name, f"b{i}"]) for i in (1, 2, 3)]
        compare["compare"](pairs, out / name, False, name)
        by_scene.append(ev.read(out / name / "results.json"))
    validate_matrix(by_scene, scenes)
    report = dict(scope="Daily" if scenes == DAILY else "Isolated", pilot=False, units=ev.UNITS, analysis=by_scene[0]["analysis"])
    report["analysis"][Path(__file__).name] = ev.sha(Path(__file__))
    for key in ("evidence", "sequence", "measurements", "comparisons"):
        report[key] = [item for r in by_scene for item in r[key]]
    compare["export_csv"](out / "rounds.csv", report["measurements"], compare["DETAILS"])
    compare["export_csv"](out / "pairs.csv", report["comparisons"], [
        "name", "measure", "pairs", "a", "a_min", "a_max", "b", "b_min", "b_max",
        "change", "change_min", "change_max", "spread", "signal"])
    with (out / "results.json").open("x", encoding="utf8") as f:
        json.dump(report, f, ensure_ascii=False, allow_nan=False, indent=2)


def run(args):
    root = args.out.resolve()
    exe = {"a": args.before.resolve(strict=True), "b": args.after.resolve(strict=True)}
    binaries = {v: ev.sha(p) for v, p in exe.items()}
    require(binaries["a"] != binaries["b"], "two different binaries required")
    scripts = {file: ev.sha(HERE / file) for file in (
        "measure-resident.ps1", "resident-sampling.ps1", "resident.ps1", "window.ps1",
        "foreground-peer.ps1", "../sample-native-performance.ps1",
        "../native-process-memory.ps1", "../native-process-tree.ps1")}
    scenes = DAILY if args.daily else SCENES
    plan = dict(binaries=binaries, scripts=scripts, scenes=scenes, order=list(ORDER))
    if args.resume:
        require(ev.read(root / "design.json") == plan, "design changed")
        records = accepted(root, plan)
    else:
        root.mkdir(parents=True, exist_ok=False)
        with (root / "design.json").open("x", encoding="utf8") as f:
            json.dump(plan, f, indent=2)
        journal(root, "started")
        records = {}
    mode = next((e["mode"] for e in compare["metrics"].records(root / "journal.jsonl")
                 if e["event"] == "accepted"), None)
    for scene, slot in schedule(scenes):
        if (scene, slot) in records:
            continue
        for trial in range(4):
            folder = scene + "-" + slot + "-" + str(time.time_ns())
            path = root / folder
            journal(root, "attempt", scene=scene, slot=slot, folder=folder)
            cmd = ["pwsh", "-NoLogo", "-NoProfile", "-NonInteractive", "-File",
                   str(HERE / "measure-resident.ps1"), "-Exe", str(exe[slot[0]]),
                   "-OutputDirectory", str(path), "-Suite", scene, "-Duration", "72", "-Warmup", "7"]
            with (root / (folder + ".txt")).open("xb") as f:
                result = subprocess.run(cmd, stdout=f, stderr=subprocess.STDOUT,
                                        creationflags=subprocess.CREATE_NO_WINDOW)
            if result.returncode:
                retry = lost_focus(read_attempts(path), scene)
                journal(root, "rejected", scene=scene, slot=slot, folder=folder, lost_focus=retry)
                if retry and trial < 3:
                    time.sleep(6)
                    continue
                raise RuntimeError(f"{folder}: check log, retry with --resume after diagnosis")
            try:
                audit, _ = check(root, scene, folder, binaries[slot[0]], scripts)
                require(mode in (None, audit["mode"]), "display mode or DPI changed across runs")
                mode = audit["mode"]
            except Exception as error:
                journal(root, "rejected", scene=scene, slot=slot, folder=folder, error=str(error))
                raise
            append_result(root, scene, slot, path, audit)
            records[scene, slot] = path
            break
    # Re-read and hash every accepted file once more after all measurement.
    publish(root, accepted(root, plan), root / "report", scenes)
    journal(root, "complete", samples=len(records))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--before", type=Path, required=True)
    parser.add_argument("--after", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--daily", action="store_true", help="five small-room scenarios, three pairs each")
    parser.add_argument("--resume", action="store_true")
    run(parser.parse_args())
