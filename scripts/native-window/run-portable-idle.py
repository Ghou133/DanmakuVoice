r"""Compare the starting MSVC binary and a portable ZIP with no synthetic feed.

python -B run-portable-idle.py --before start.exe --after portable.exe --out D:\qa\idle
Resume after diagnosing interruptions with --resume. Never overwrite a run.
Use --audit to recheck all raw files against the initial design and final report.
"""
import argparse
import json
from pathlib import Path
import runpy
import subprocess
import sys
import time

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
matrix = runpy.run_path(str(HERE / "run-resident-matrix.py"))
idle = runpy.run_path(str(HERE / "summarize-portable-idle.py"))
ev, require, journal = (matrix[k] for k in ("ev", "require", "journal"))
ROUTES = {"a": "StartingPoint", "b": "Account", "d": "Direct"}
SCENES = idle["SCENES"]
SCHEDULE = [(s, v) for s in SCENES[:4] for v in matrix["ORDER"]] + [(s, "d") for s in SCENES]
# --daily keeps all three matched minimized comparisons and adds separate
# no-argument measurements of the portable build with and without the overlay.
DAILY = [("min", slot) for slot in matrix["ORDER"]] + [("min", "d"), ("tray-overlay", "d")]
DRIVER = "measure-portable-idle.ps1"


def verify(root, plan, scene, slot, folder):
    prefix = scene + "-" + slot + "-"
    require(folder.startswith(prefix) and folder[len(prefix):].isdecimal(), "invalid folder")
    row, audit = idle["validate"](root / folder)
    require(row["name"] == scene and row["entry"] == ROUTES[slot[0]]
            and row["binary"] == plan["binaries"]["a" if slot[0] == "a" else "b"]
            and audit["plan"]["scripts"] == plan["scripts"]
            and audit["plan"]["options"]["imageAudit"] == plan["imageAudit"]
            and audit["plan"]["options"]["duration"] == 72 and row["warmup"] == 7,
            f"{folder}: design mismatch")
    audit["mode"] = [row["display_mode"], row["dpi"]]
    return row, audit


def same_display(first, current):
    return all(first[k] == current[k] for k in ("dpi", "display_mode"))


def previous(root, plan, schedule=SCHEDULE):
    require(schedule in (SCHEDULE, DAILY) and plan["schedule"] == [list(x) for x in schedule],
            "unexpected portable schedule")
    rows, audits = [], []
    for event in idle["metrics"].records(root / "journal.jsonl"):
        if event["event"] != "accepted":
            continue
        scene, slot = event["scene"], event["slot"]
        require(len(rows) < len(schedule) and (scene, slot) == schedule[len(rows)],
                "out-of-order accepted run")
        row, audit = verify(root, plan, scene, slot, event["folder"])
        require(event["digest"] == audit["raw_sha256"] and event["binary"] == row["binary"]
                and event["mode"] == audit["mode"]
                and (not rows or rows[-1]["end"] < row["start"] and same_display(rows[0], row)),
                f"{event['folder']}: changed data, overlap or display change")
        rows.append(row)
        audits.append(audit)
    return rows, audits


def report(rows, audits, schedule=SCHEDULE):
    require(schedule in (SCHEDULE, DAILY) and len(rows) == len(audits) == len(schedule),
            "incomplete or unknown portable design")
    require(all(row["name"] == scene and row["entry"] == ROUTES[slot[0]]
                for row, (scene, slot) in zip(rows, schedule, strict=True)), "unexpected portable order")
    results = {}
    for i, scene in enumerate(name for name, slot in schedule if slot == "a1"):
        selection = slice(i * 6, i * 6 + 6)
        results[scene] = idle["paired"](rows[selection], audits[selection])
    return dict(rows=rows, evidence=audits, comparisons=results, units=ev.UNITS)


def run(args):
    root = args.out.resolve()
    schedule = DAILY if args.daily else SCHEDULE
    design = root / "design.json"
    summary = root / "results.json"
    if args.audit:
        require(report(*previous(root, ev.read(design), schedule), schedule) == ev.read(summary),
                "report changed")
        print(f"Verified {len(schedule)} samples")
        return
    require(args.before and args.after, "two ordinary binaries required")
    files = {"a": args.before.resolve(strict=True), "b": args.after.resolve(strict=True)}
    bins = {k: ev.sha(v) for k, v in files.items()}
    require(bins["a"] != bins["b"], "two different ordinary binaries required")
    scripts = {file: ev.sha(HERE / file) for file in (
        DRIVER, "resident-sampling.ps1", "resident.ps1", "window.ps1", "foreground-peer.ps1",
        "../sample-native-performance.ps1", "../native-process-memory.ps1", "../native-process-tree.ps1")}
    plan = dict(binaries=bins, scripts=scripts, imageAudit=ev.sha(HERE / "image-evidence.ps1"),
                schedule=[list(r) for r in schedule], routes=ROUTES)
    if args.resume:
        require(ev.read(design) == plan and not summary.exists(), "design changed or report exists")
    else:
        root.mkdir(parents=True, exist_ok=False)
        with design.open("x", encoding="utf8") as f:
            json.dump(plan, f, indent=2)
        journal(root, "started")
    rows, _ = previous(root, plan, schedule)
    for scene, slot in schedule[len(rows):]:
        folder = f"{scene}-{slot}-{time.time_ns()}"
        entry = ROUTES[slot[0]]
        exe = files["a" if slot[0] == "a" else "b"]
        path = root / folder
        journal(root, "attempt", scene=scene, slot=slot, folder=folder)
        cmd = ["pwsh", "-NoLogo", "-NoProfile", "-NonInteractive", "-File", str(HERE / DRIVER),
               "-Exe", str(exe), "-OutputDirectory", str(path), "-Scene", scene, "-Entry", entry]
        try:
            with (root / (folder + ".txt")).open("xb") as f:
                subprocess.run(cmd, stdout=f, stderr=subprocess.STDOUT, check=True,
                               creationflags=subprocess.CREATE_NO_WINDOW)
            row, audit = verify(root, plan, scene, slot, folder)
            require(not rows or rows[-1]["end"] < row["start"] and same_display(rows[0], row),
                    "changed display or overlapping runs")
        except Exception as error:
            journal(root, "rejected", scene=scene, slot=slot, folder=folder, error=str(error))
            raise
        matrix["append_result"](root, scene, slot, path, audit)
        rows.append(row)
    result = report(*previous(root, plan, schedule), schedule)
    with summary.open("x", encoding="utf8") as f:
        json.dump(result, f, ensure_ascii=False, allow_nan=False, indent=2)
    journal(root, "complete", samples=len(rows))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--before", type=Path)
    p.add_argument("--after", type=Path)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--daily", action="store_true", help="minimized A/B and two direct portable checks")
    action = p.add_mutually_exclusive_group()
    action.add_argument("--resume", action="store_true")
    action.add_argument("--audit", action="store_true")
    run(p.parse_args())
