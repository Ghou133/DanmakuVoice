"""Validate interleaved native performance runs and publish the raw paired spread.

One --pair A B per pair, in actual chronological pair order. Each directory
must be produced by measure-resident.ps1. Use --pilot only for exploration.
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
spec = importlib.util.spec_from_file_location("metrics", Path(__file__).with_name("summarize-resident.py"))
metrics = importlib.util.module_from_spec(spec)
spec.loader.exec_module(metrics)

MEASURES = ["cpu", "rootCpu", "ws", "commit", "gpu", "dedicated", "shared", "handles",
            "feed", "projections", "logic", "root", "child", "restore", "root_draw95",
            "child_draw95", "root_p50", "root_p95", "root_p99", "child_p50",
            "child_p95", "child_p99", "first", "first95", "first99", "jitter95", "peak"]
DETAILS = ["variant", "pair", "run", "name", "binary", "sha", "dpi", "seconds",
           "n", "span", "tree_max", "states", "wrong", "expected", "received", "history",
           "enqueued", "pcm", "drained", "unchanged"] + MEASURES


def validate(folder, pilot):
    runs = list(folder.glob("run-*"))
    if len(runs) != 1:
        raise ValueError(f"Expected one isolated run at {folder}")
    run = runs[0]
    trace = list(metrics.records(run / "actions.jsonl"))
    assert trace[-1]["kind"] == "exit" and trace[-1]["details"] == 0, folder
    assert any(e["kind"] == "complete" for e in trace), folder
    assert not any(e["kind"] in ("forced-test-cleanup", "failed") for e in trace)
    rows = list(metrics.analyze(run))
    assert rows and len(rows) == len({r["name"] for r in rows})
    for row in rows:
        name = row["name"]
        assert not row["wrong"] and row["drained"], (folder, name)
        assert row["history"] == row["pcm"] == row["expected"]
        assert not any(row[k] for k in ("errors", "filtered", "no_voice"))
        if not pilot:
            assert row["seconds"] >= 60 and row["span"] >= 60, (folder, name, row["span"])
        if name.split("-")[0] in ["beside", "covered", "min", "tray"]:
            assert row["restore"] is not None
        states = metrics.read(run / (name+"-states.json"))
        assert all(s["main"]["dpi"] == row["dpi"] for s in states)
        if not pilot and name.split("-")[0] in ("covered", "beside"):
            assert all(s["placement"][name.split("-")[0]] for s in states)
        if not name.startswith("min-"):
            assert all(s["main"]["client"][2:] == [round(i*row["dpi"]/96) for i in (1040,740)]
                       for s in states)
    return rows, (trace[0]["utc"], trace[-1]["utc"])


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


def compare(pairs, out, pilot):
    if not pilot and len(pairs) < 3:
        raise ValueError("Three or more measured pairs required")
    details = []
    bins = defaultdict(set)
    phases = {}
    by = defaultdict(lambda: defaultdict(list))
    sequence = []
    order = []
    for i, pair in enumerate(pairs):
        bounds = []
        for label, source in zip("AB", pair):
            rows, window = validate(source, pilot)
            bounds.append((*window, label))
            for row in rows:
                key = row["name"]
                bins[label].add(row["binary"])
                signature = (row["sha"], row["dpi"], row["expected"])
                if key in phases:
                    assert phases[key] == signature
                phases[key] = signature
                row.update(variant=label, pair=i+1)
                details.append(row)
                by[key][label].append(row)
            if not order:
                order = [row["name"] for row in rows]
            assert order == [row["name"] for row in rows]
        first, second = sorted(bounds)
        if not pilot:
            assert first[1] < second[0] and (not sequence or sequence[-1][1] < first[0])
            if sequence:
                assert sequence[-1][2] == first[2], "Expected AB BA AB or BA AB BA"
        sequence.extend([first, second])
    assert all(len(versions)==1 for versions in bins.values()), "A binary changed across pairs"
    assert bins["A"] != bins["B"]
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
        json.dump(dict(pilot=pilot, sequence=sequence, measurements=details, comparisons=comparisons),
                  f, ensure_ascii=False, allow_nan=False, indent=2)
    for label in "AB":
        group = [r for r in details if r["variant"] == label]
        print(label, len(group), {k: sum(row[k] for row in group)
                                  for k in ("received", "history", "enqueued", "pcm", "wrong")})
    print("order", "".join(e[2] for e in sequence))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--pair", type=Path, nargs=2, action="append", required=True)
    parser.add_argument("--pilot", action="store_true")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    compare(args.pair, args.out, args.pilot)
