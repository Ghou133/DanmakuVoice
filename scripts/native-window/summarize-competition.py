"""Frame pacing of the project's separate DXGI rendering peer.

The interval measured here is between successive Present(1, 0) returns,
including time waiting for the previous frame. Actual scanout is not inferred
from this interval or from zero/absent DXGI sync counters.
"""
import argparse
import csv
import json
import math
import statistics
from pathlib import Path


def percentile(values, level):
    return sorted(values)[math.ceil(len(values) * level) - 1] if values else None


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def analyze(folder, nominal_ms):
    runs = list(folder.glob("run-*"))
    assert len(runs) == 1
    run = runs[0]
    info = read(run / "results.json")
    peer = run / "peer"
    width, height, hz, start, warm, duration, waves, count = map(
        int, (peer / "metrics.txt").read_text().split())
    assert width == 1920 and height == 1080 and duration == info["seconds"]
    assert waves == info["waves"] and warm == info["warmup"]
    with (peer / "present.csv").open() as f:
        data = list(csv.DictReader(f))
    assert len(data) == count and all(int(r["present"]) == n + 1 for n, r in enumerate(data))
    rows = [s for s in data if s["measured"] == "1"]
    assert rows and float(rows[-1]["ms"]) >= (duration + warm)*1000
    bad = sum(r["focused"] != "1" for r in rows)
    intervals = [float(r["return_ms"]) for r in rows]
    valid = [r for r in rows if r["stats_hr"] == "0" and int(r["sync_qpc"]) > 0
             and int(r["vblank"]) > 0]
    scanout_steps = [(int(b["vblank"]) - int(a["vblank"]))
                     for a, b in zip(valid, valid[1:]) if int(b["shown"]) == int(a["shown"]) + 1]
    info.update(name=folder.name, width=width, height=height, measured=len(rows), wrong=bad,
                seconds_observed=sum(intervals)/1000, fps=1000/statistics.fmean(intervals),
                p50=percentile(intervals, .50), p95=percentile(intervals, .95),
                p99=percentile(intervals, .99), p999=percentile(intervals, .999),
                longest=max(intervals), nominal=nominal_ms,
                long15=sum(t > nominal_ms*1.5 for t in intervals),
                long25=sum(t > nominal_ms*2.5 for t in intervals),
                over33=sum(t > 100/3 for t in intervals),
                vblank_sample_count=len(scanout_steps),
                vblank_skip=sum(t > 1 for t in scanout_steps) if scanout_steps else None)
    if not info["alone"]:
        info["app"] = read(folder / "lake-test.json")["sha256"]
        after = read(run / "resident" / f"{info['after']}.json")
        samples = after["samples"]
        assert info["pcm"] == info["expected"] == len(samples["input"])
        assert [r[0] for r in samples["pcm"]] == [r[0] for r in samples["input"]]
        info["pcm95"] = percentile([(r[2] - r[1])/1000 for r in samples["pcm"]], .95)
        info["peak"] = samples["peak_pending"]
    return info


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("runs", nargs="+", type=Path)
    parser.add_argument("--hz", type=float, required=True)
    parser.add_argument("--json", type=Path)
    args = parser.parse_args()
    all_rows = [analyze(run, 1000/args.hz) for run in args.runs]
    keys = "name seconds_observed waves measured wrong fps p50 p95 p99 p999 longest long15 long25 over33 pcm root child".split()
    print("\t".join(keys))
    for row in all_rows:
        print("\t".join(str(round(row[k], 4)) if isinstance(row.get(k), float)
                        else str(row.get(k, "-")) for k in keys))
    if args.json:
        with args.json.open("x", encoding="utf8") as f:
            json.dump(all_rows, f, ensure_ascii=False, allow_nan=False, indent=2)
    assert not any(row["wrong"] for row in all_rows), "lost foreground focus in a measured interval"
