"""Validate interleaved native performance runs and publish the raw paired spread.

One --pair A B per pair, in actual chronological pair order. Each directory
must be produced by measure-resident.ps1. Use --pilot only for exploration.
The formal default requires Full. Specify --suite explicitly for a narrower
predefined comparison. -Only and legacy runs are always exploratory.
"""
import argparse
import csv
import importlib.util
import json
import statistics
import sys
from collections import defaultdict
from pathlib import Path

sys.dont_write_bytecode = True


def sibling(name):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(name + ".py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


ev = sibling("resident_evidence")
require = ev.require
metrics = sibling("summarize-resident")
active = sibling("active-intervals")


FRONT = ["lake-idle-off", "editor-idle-off", "lake-stream-off"]
SHORT = ["min-stream-off", "tray-burst-off", "min-idle-on", "tray-stream-on"]
SUITES = {
    "Front": FRONT, "Short": SHORT, "Key": SHORT + ["beside-stream-off", "covered-stream-off"],
    "Full": FRONT + [f"{s}-{k}-{d}" for d in ("off", "on")
                     for s in ("beside", "covered", "min", "tray") for k in ("idle", "stream", "burst")],
}

# A full matrix can also be collected with one fresh process per named
# phase. A single such pair only supports a claim for that exact phase.
DAILY = ["min-idle-off", "min-sparse-off", "beside-cluster-off", "tray-idle-on", "tray-stream-on"]
SINGLE = set(SUITES["Full"]) | set(DAILY)
SUITES.update({scene: [scene] for scene in sorted(SINGLE)})

MEASURES = ["cpu", "rootCpu", "ws", "commit", "gpu", "dedicated", "shared", "dxgi_local", "dxgi_nonlocal", "handles",
            "feed", "projections", "logic", "root", "child", "restore", "root_draw95",
            "child_draw95", "root_p50", "root_p95", "root_p99", "child_p50",
            "child_p95", "child_p99", "first", "first95", "first99", "jitter95", "peak"]
MEASURES += [key + suffix for key in ev.METRICS for suffix in ("_p95", "_max")]
MEASURES += ["active_frames", "frames_min", "active_ms", "no_callback",
             "first_p95_ms", "gap_p95_ms", "gap_p99_ms", "gap_max_ms", "gap_gt20ms", "tail_p95_ms", "tail_max_ms"]
DETAILS = ["variant", "pair", "run", "name", "binary", "sha", "dpi", "display_mode", "seconds",
           "status", "viewport", "groups", "overlay_geometry", "max_gap", "state_gap_ms",
           "initial_history", "pcm_samples", "editor_edits", "invalid_counters", *[key+"_n" for key in ev.METRICS],
           "n", "span", "tree_max", "states", "wrong", "expected", "received", "history",
           "enqueued", "pcm", "drained", "unchanged"] + MEASURES


def timeline(kind, seconds):
    if kind == "idle":
        return []
    if kind == "sparse":
        return [[t, 1, 740] for t in range(1500, seconds*1000-900, 36000)]
    if kind == "cluster":
        return [[150, 6, 400]]
    require(kind in ("stream", "burst"), "invalid timeline kind")
    step, tail, count, duration = (840, 900, 1, 740) if kind == "stream" else (2100, 1550, 12, 100)
    return [[t, count, duration] for t in range(150, seconds*1000-tail, step)]


def suppress_short_tails(row, activity):
    # The unabridged per-event timings stay in the underlying JSON. Do not
    # promote a two-message maximum to a P95 or a P99 in the formal reports.
    if row["pcm"] < 20:
        row["first95"] = row["jitter95"] = None
    if row["pcm"] < 100:
        row["first99"] = None
    for viewport in ("root", "child"):
        if row[viewport] < 20:
            row[viewport + "_draw95"] = None
    for series in ("first", "gap", "tail"):
        count = activity.get(series + "_n", 0)
        for p, minimum in ((95, 20), (99, 100)):
            k = f"{series}_p{p}_ms"
            if k in row and count < minimum:
                row[k] = None


def validate(folder, pilot, suite="Full"):
    runs = list(folder.glob("run-*"))
    require(len(runs) == 1, f"Expected one isolated run at {folder}")
    run = runs[0]
    trace = list(metrics.records(run / "actions.jsonl"))
    audit = ev.audit_run(run, trace, "measure-resident.ps1", pilot)
    plan = audit["plan"]
    rows = list(metrics.analyze(run))
    names = [r["name"] for r in rows]
    require(names and len(names) == len(set(names)), f"{folder}: missing or duplicate phases")
    if plan:
        options = plan["options"]
        require(names == options["phases"], f"{folder}: incomplete declared phase sequence")
    if not pilot:
        require(not options["only"] and options["suite"] == suite and names == SUITES[suite]
                and 3 <= options["warmup"] <= 30 and 60 <= options["duration"] <= 300,
                f"{folder}: expected complete {suite} suite, use --pilot for exploratory data")
    if not pilot and suite in SINGLE:
        require(not any(e["kind"] == "interrupted" for e in trace)
                and all(e["details"]["foreground"] for e in trace if e["kind"] == "key-state"),
                f"{folder}: foreground transfer during isolated scenario")
    restores = [e["details"] for e in trace if e["kind"] == "restore"]
    require([r["name"] for r in restores] == [n for n in names if n.split("-")[0]
            in ("covered", "beside", "min", "tray")], f"{folder}: missing or duplicate restores")
    restored = {r["name"]: r for r in restores}
    seen = set()
    for i, (row, activity) in enumerate(zip(rows, active.analyze(run), strict=True)):
        name = row["name"]
        label = f"{folder}: {name}"
        state, kind, display = name.split("-")
        require(not row["wrong"] and row["drained"] and row["history"] == row["pcm"] == row["expected"]
                and not any(row[k] for k in ("errors", "filtered", "no_voice")), f"{label}: state or drain")
        require(activity["name"] == name and activity["status"] != "invalid",
                f"{label}: {activity.get('reason', 'phase order mismatch')}")
        for key in ("status", "viewport", "groups", *MEASURES):
            if key in activity:
                row[key] = activity[key]
            elif key not in row:
                row[key] = None
        suppress_short_tails(row, activity)
        if name in restored:
            require(row["restore"] is not None, f"{label}: missing restore")
        states = metrics.read(run / (name+"-states.json"))
        row["display_mode"] = ev.display_mode(states, pilot)
        require(all(s["main"]["dpi"] == row["dpi"] for s in states), f"{label}: DPI changed")
        if state != "min":
            require(all(s["main"]["client"][2:] == [round(i*row["dpi"]/96) for i in (1040, 740)]
                        for s in states), f"{label}: window size changed")
        if not pilot:
            duration = options["duration"]
            require(duration <= row["seconds"] <= duration+2 and row["status"] != "missing_callbacks",
                    f"{label}: duration mismatch or missing callback")
            require(metrics.read(run / (name+"-input.json")) == timeline(kind, duration),
                    f"{label}: wrong input timeline")
            require(row["initial_history"] == sum(g[1] for g in timeline(kind, options["warmup"])),
                    f"{label}: wrong warmup message count")
            if state == "editor":
                require(row["editor_edits"] >= duration * 1000 // 2400,
                        f"{label}: missing scheduled editor input")
            ev.coverage(row, duration, plan["pid"])
            ev.states_ok(states, state, display == "on", plan["pid"], duration)
            before, after = (ev.reply(run, row[k]) for k in ("before", "after"))
            history = after["live"]["history"]
            require(history["session_id"] not in seen and history["session_id"] ==
                    before["live"]["history"]["session_id"] and history["room_id"] == 77 + i % 2,
                    f"{label}: stale room or history")
            seen.add(history["session_id"])
            if name in restored:
                ev.restored(run, restored[name], history, plan["pid"])
            elif state == "lake":
                ev.view(after, history)
    return rows, (trace[0]["utc"], trace[-1]["utc"]), audit


def delta(values_a, values_b):
    pairs = [(a, b) for a, b in zip(values_a, values_b) if a is not None and b is not None]
    if not pairs:
        return {"pairs": 0, "signal": "missing"}
    x, y = zip(*pairs)
    changes = [b-a for a, b in pairs]
    spread = max(max(x)-min(x), max(y)-min(y))
    result = dict(pairs=len(pairs), a=statistics.fmean(x), a_min=min(x), a_max=max(x),
                  b=statistics.fmean(y), b_min=min(y), b_max=max(y),
                  change=statistics.fmean(changes), change_min=min(changes), change_max=max(changes),
                  spread=spread, signal="overlap")
    if len(pairs) < 3 or len(pairs) < len(values_a):
        result["signal"] = "short"
    elif max(y) < min(x) and -result["change"] > spread:
        result["signal"] = "lower"
    elif min(y) > max(x) and result["change"] > spread:
        result["signal"] = "higher"
    elif min(x) == max(x) == min(y) == max(y):
        result["signal"] = "identical"
    return result


def export_csv(path, rows, keys):
    with path.open("x", newline="", encoding="utf-8-sig") as f:
        w = csv.DictWriter(f, fieldnames=keys, extrasaction="ignore")
        w.writeheader()
        for row in rows:
            w.writerow(row)


def compare(pairs, out, pilot, suite="Full"):
    if not pilot and len(pairs) < 3:
        raise ValueError("Three or more measured pairs required")
    details = []
    bins = defaultdict(set)
    phases = {}
    by = defaultdict(lambda: defaultdict(list))
    sequence = []
    order = []
    audits = []
    controls = None
    for i, pair in enumerate(pairs):
        bounds = []
        for label, source in zip("AB", pair):
            rows, window, audit = validate(source, pilot, suite)
            audit.update(variant=label, pair=i+1)
            audits.append(audit)
            if not pilot:
                inputs = (audit["plan"]["scripts"], audit["plan"]["options"])
                require(controls is None or controls == inputs, "Harness, duration or warmup changed")
                controls = inputs
            bounds.append((*window, label))
            for row in rows:
                key = row["name"]
                bins[label].add(row["binary"])
                signature = (row["sha"], row["dpi"], row["display_mode"], row["expected"], row["overlay_geometry"],
                             row["pcm_samples"], row["initial_history"], row["editor_edits"])
                if key in phases:
                    require(phases[key] == signature, f"{key}: workload or geometry changed")
                phases[key] = signature
                row.update(variant=label, pair=i+1)
                details.append(row)
                by[key][label].append(row)
            if not order:
                order = [row["name"] for row in rows]
            require(order == [row["name"] for row in rows], "Phase order changed")
        first, second = sorted(bounds)
        if not pilot:
            require(first[1] < second[0] and (not sequence or sequence[-1][1] < first[0]),
                    "Overlapping, reused or unordered runs")
            if sequence:
                require(sequence[-1][2] == first[2], "Expected AB BA AB or BA AB BA")
        sequence.extend([first, second])
    require(all(len(versions) == 1 for versions in bins.values()), "A binary changed across pairs")
    require(bins["A"] != bins["B"], "A and B are the same binary")
    comparisons = []
    for name, groups in by.items():
        for key in MEASURES:
            result = delta(*([row[key] for row in groups[v]] for v in "AB"))
            comparisons.append(dict(name=name, measure=key, **result))
    out.mkdir(parents=True, exist_ok=False)
    export_csv(out / "rounds.csv", details, DETAILS)
    export_csv(out / "pairs.csv", comparisons, [
        "name", "measure", "pairs", "a", "a_min", "a_max", "b", "b_min", "b_max",
        "change", "change_min", "change_max", "spread", "signal"])
    with (out / "results.json").open("x", encoding="utf-8") as f:
        analysis = {s: ev.sha(Path(__file__).with_name(s)) for s in
                    ("compare-resident.py", "active-intervals.py", "resident_evidence.py", "summarize-resident.py")}
        json.dump(dict(pilot=pilot, scope="exploratory" if pilot else suite, units=ev.UNITS,
                       analysis=analysis, evidence=audits, sequence=sequence,
                       measurements=details, comparisons=comparisons),
                  f, ensure_ascii=False, allow_nan=False, indent=2)
    for label in "AB":
        group = [r for r in details if r["variant"] == label]
        print(label, len(group), {k: sum(row[k] for row in group)
                                  for k in ("received", "history", "enqueued", "pcm", "wrong")})
    print("pilot" if pilot else suite, "order", "".join(e[2] for e in sequence))
    for audit in audits:
        for warning in audit["warnings"]:
            print(audit["run"], warning)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--pair", type=Path, nargs=2, action="append", required=True)
    parser.add_argument("--pilot", action="store_true")
    parser.add_argument("--suite", choices=tuple(SUITES), default="Full")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    compare(args.pair, args.out, args.pilot, args.suite)
