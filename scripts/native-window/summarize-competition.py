"""Frame pacing of the project's separate DXGI rendering peer.

The interval measured here is between successive Present(1, 0) returns,
including time waiting for the previous frame. Actual scanout is not inferred
from this interval or from zero/absent DXGI sync counters.
"""
import argparse
import csv
import json
import math
import runpy
import statistics
from pathlib import Path


bench = runpy.run_path(str(Path(__file__).with_name("compare-resident.py")))
ev, metrics = bench["ev"], bench["metrics"]


def percentile(values, level):
    return sorted(values)[math.ceil(len(values) * level) - 1] if values else None


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def require(cond, message):
    if not cond:
        raise ValueError(message)


def display_timing(lines, frequency, nominal_ms):
    """The test clock and monitor mode can change between logins."""
    values = [list(map(int, line.split())) for line in lines if line.strip()]
    require(len(values) == 2 and all(len(v) == 11 for v in values), "incomplete display samples")
    before, after = values
    require(before[1:8] == after[1:8] and before[0] < after[0], "display mode changed")
    _, dpi, width, height, mode, hr, num, den, *_ = before
    require(dpi > 0 and width >= 1920 and height >= 1080 and mode > 1, "invalid primary mode")
    # Prefer a valid rational refresh for this primary display. If desktop
    # timing is unavailable, use the actual configured display frequency.
    has_clock = hr == 0 and min(num, den) > 0
    rate = num/den if has_clock else mode
    require(abs(rate-mode) <= 1.1, "desktop and display clocks disagree")
    if nominal_ms is not None:
        require(abs(1000/nominal_ms-rate) < 0.1, "incorrect requested refresh")
    elapsed = (after[0]-before[0])/frequency
    counts = {}
    for i, label in enumerate(("refresh", "composed", "displayed"), 8):
        delta = after[i]-before[i]
        counts[label] = delta if hr == 0 and delta >= 0 else None
    return dict(width=width, height=height, dpi=dpi, mode_hz=mode, nominal_hz=rate,
                numerator=num if has_clock else None, denominator=den if has_clock else None,
                seconds=elapsed, **counts)


def validate_series(rows):
    require(len(rows) == 9, "expected three full rotations")
    require(all(r.get("display") and not r["wrong"] and r["seconds"] >= 60 and
                abs(r["seconds_observed"]-r["seconds"]) < 1 for r in rows),
            "missing clock, foreground loss or incomplete duration")
    require(len({(r["waves"], r["warmup"], r["seconds"], r["peer"], r["display"]["dpi"],
                  r["nominal"], r["display"]["width"], r["display"]["height"]) for r in rows}) == 1,
            "renderer or presentation conditions changed")
    require(all(a["goUtcMicros"] + (a["warmup"]+a["seconds"])*1_000_000 < b["goUtcMicros"]
                for a, b in zip(rows, rows[1:])), "overlapping or out-of-order trials")
    a, b = rows[1].get("app"), rows[2].get("app")
    require(a and b and a != b and [r.get("app") for r in rows] == [None,a,b,b,None,a,a,b,None],
            "expected rotations 0AB, B0A, AB0")
    apps = [r for r in rows if not r["alone"]]
    require(len(apps) == 6 and len({(r["events"], r["overlay"], r["expected"]) for r in apps}) == 1,
            "changed load")


def analyze(folder, nominal_ms):
    runs = list(folder.glob("run-*"))
    require(len(runs) == 1, "one fresh renderer process required")
    run = runs[0]
    info = read(run / "results.json")
    peer = run / "peer"
    width, height, hz, start, warm, duration, waves, count = map(
        int, (peer / "metrics.txt").read_text().split())
    require(width == 1920 and height == 1080 and duration == info["seconds"], "wrong dimensions or duration")
    require(waves == info["waves"] and warm == info["warmup"], "wrong load or warmup")
    display = peer / "display.txt"
    if display.exists():
        info["display"] = display_timing(display.read_text().splitlines(), hz, nominal_ms)
        nominal_ms = 1000/info["display"]["nominal_hz"]
    require(nominal_ms is not None and nominal_ms > 0, "old probe requires an explicit --hz")
    with (peer / "present.csv").open() as f:
        data = list(csv.DictReader(f))
    require(len(data) == count and all(int(r["present"]) == n+1 for n, r in enumerate(data)),
            "present sequence mismatch")
    prev = start
    for sample in data:
        current = int(sample["qpc"])
        require(current > prev and abs(float(sample["return_ms"])-1000*(current-prev)/hz) < .00001
                and abs(float(sample["ms"])-1000*(current-start)/hz) < .00001
                and int(sample["measured"]) == int(prev >= start + warm*hz), "frame clock mismatch")
        prev = current
    rows = [s for s in data if s["measured"] == "1"]
    require(rows and float(rows[-1]["ms"]) >= (duration + warm)*1000, "incomplete measured window")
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
        require(info["pcm"] == info["expected"] == len(samples["input"]) and
                [r[0] for r in samples["pcm"]] == [r[0] for r in samples["input"]], "input or PCM mismatch")
        info["pcm95"] = percentile([(r[2] - r[1])/1000 for r in samples["pcm"]], .95)
        info["peak"] = samples["peak_pending"]
        if display.exists():
            # Verify the input, process ownership and the main window staying
            # in the tray independently of the renderer's foreground samples.
            require(read(folder / "lake-test.json")["mode"] == "Bench" and
                    ev.sha(folder / "app" / "danmakuvoice-native.exe") == info["app"], "binary mismatch")
            input_path = run / "events.json"
            require(ev.sha(input_path) == info["events"], "changed input")
            timeline = read(input_path)
            require(timeline == [[at, 1, 740] for at in range(150, (warm+duration)*1000-900, 840)],
                    "wrong input timeline")
            before = ev.reply(run, info["before"])
            after = ev.reply(run, info["after"])
            require(after["live"]["overlay"] == info["overlay"] and not after["pending"]
                    and not after["busy"] and not after["playing"], "queue did not drain")
            for k in ("received", "enqueued"):
                require(after["live"][k] - before["live"][k] == len(timeline), "missing messages")
            require(after["live"]["history"]["messages"] - before["live"]["history"]["messages"]
                    == len(timeline) == info["expected"], "history mismatch")
            states = read(run / "states.json")
            events = list(metrics.records(run / "actions.jsonl"))
            require(events[-1]["kind"] == "exit" and events[-1]["details"] == 0 and
                    sum(e["kind"] == "complete" for e in events) == 1 and
                    not any(e["kind"] in ("failed", "forced-test-cleanup") for e in events),
                    "incomplete benchmark")
            root, = [e["details"] for e in events if e["kind"] == "created"]
            require(states and states[-1]["ms"] - states[0]["ms"] >= (warm+duration)*1000-1800 and
                    all(0 < v["ms"]-u["ms"] < 1800 for u,v in zip(states, states[1:])), "window sampling gap")
            for snap in states:
                m, child = snap["main"], snap["overlay"]
                require(m["pid"] == root["pid"] and m["hwnd"] == root["hwnd"] and not m["visible"]
                        and not m["foreground"] and not m["iconic"], "main window reappeared")
                require(bool(child) == info["overlay"] and (not child or (
                        child["pid"] == root["pid"] and child["hwnd"] == states[0]["overlay"]["hwnd"]
                        and child["visible"] and not child["iconic"] and not child["foreground"]
                        and child["client"][2:] == [1920,1080])), "output window mismatch")
            require(len(samples["root"]) == info["root"] and len(samples["child"]) == info["child"]
                    and bool(info["child"]) == info["overlay"] and not samples["faults"]
                    and not samples["cancelled"], "callback or playback mismatch")
            info["states"] = len(states)
    return info


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("runs", nargs="+", type=Path)
    parser.add_argument("--hz", type=float, help="only needed for old probes without display.txt")
    parser.add_argument("--rotations", action="store_true")
    parser.add_argument("--json", type=Path)
    args = parser.parse_args()
    if args.hz is not None:
        require(math.isfinite(args.hz) and args.hz > 1, "invalid requested frequency")
    all_rows = [analyze(run, 1000/args.hz if args.hz else None) for run in args.runs]
    require(not any(row["wrong"] for row in all_rows), "lost foreground focus in a measured interval")
    if args.rotations:
        validate_series(all_rows)
    keys = "name seconds_observed waves measured wrong fps p50 p95 p99 p999 longest long15 long25 over33 pcm root child".split()
    print("\t".join(keys))
    for row in all_rows:
        print("\t".join(str(round(row[k], 4)) if isinstance(row.get(k), float)
                        else str(row.get(k, "-")) for k in keys))
    if args.json:
        with args.json.open("x", encoding="utf8") as f:
            json.dump(all_rows, f, ensure_ascii=False, allow_nan=False, indent=2)
